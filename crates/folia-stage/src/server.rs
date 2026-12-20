// Loopback Stage API server: Bearer-authenticated HTTP endpoints, staged media assets, range responses and player backend hooks.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use lofty::prelude::*;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::Incoming;
use hyper::header::{ACCEPT_RANGES, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::{StageLyricsClock, StageLyricsSession, StageMediaSession, StageSource, StageState};

const JSON_BODY_LIMIT: usize = 2 * 1024 * 1024;
const MULTIPART_FIELD_LIMIT: usize = 2 * 1024 * 1024;
const MULTIPART_FILE_LIMIT: u64 = 1024 * 1024 * 1024;
const MULTIPART_FILE_COUNT_LIMIT: usize = 3;
const MULTIPART_PART_COUNT_LIMIT: usize = 10;
const MULTIPART_FIELD_COUNT_LIMIT: usize = 10;
const SESSION_RETENTION_LIMIT: usize = 12;
const MAX_CONNECTIONS: usize = 32;

type Body = http_body_util::combinators::BoxBody<Bytes, Infallible>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageBackendError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
}

impl StageBackendError {
    pub fn unavailable(action: &str) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: format!("STAGE_PLAYER_{action}_UNAVAILABLE"),
            message: "No Stage player backend is connected.".to_owned(),
        }
    }
}

/// Host playback hook owned outside this crate. Read endpoints are synchronous snapshots; mutating operations are async.
pub trait StagePlayerBackend: Send + Sync {
    fn status(&self) -> Value {
        fallback_player_status()
    }
    fn time(&self) -> Value {
        let status = self.status();
        json!({
            "playbackContext": status.get("playbackContext").cloned().unwrap_or(Value::Null),
            "playerState": status.get("playerState").cloned().unwrap_or(Value::Null),
            "positionMs": status.get("positionMs").cloned().unwrap_or(Value::from(0)),
            "durationMs": status.get("durationMs").cloned().unwrap_or(Value::from(0)),
            "sampledAtMs": status.get("sampledAtMs").cloned().unwrap_or(Value::from(now_ms())),
        })
    }
    fn queue(&self, offset: usize, limit: usize, around_current: bool) -> Value {
        let status = self.status();
        let empty = Vec::new();
        let items = status.pointer("/queue/items").and_then(Value::as_array).unwrap_or(&empty);
        let returned: Vec<Value> = items.iter().skip(offset).take(limit).cloned().collect();
        json!({
            "playbackContext": status.get("playbackContext").cloned().unwrap_or(Value::Null),
            "queueCapabilities": status.get("queueCapabilities").cloned().unwrap_or(Value::Null),
            "queue": {
                "items": returned,
                "offset": offset,
                "limit": limit,
                "returned": items.iter().skip(offset).take(limit).count(),
                "length": items.len(),
                "currentIndex": status.pointer("/queue/currentIndex").cloned().unwrap_or(Value::from(-1)),
            }
        })
    }
    fn search<'a>(&'a self, _payload: &'a Value) -> BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async { Err(StageBackendError::unavailable("SEARCH")) })
    }
    fn play<'a>(&'a self, _payload: &'a Value) -> BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async { Err(StageBackendError::unavailable("PLAY")) })
    }
    fn control<'a>(&'a self, _payload: &'a Value) -> BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async { Err(StageBackendError::unavailable("CONTROL")) })
    }
    fn queue_operation<'a>(&'a self, _payload: &'a Value) -> BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async { Err(StageBackendError::unavailable("QUEUE")) })
    }
}

pub struct NullPlayerBackend;
impl StagePlayerBackend for NullPlayerBackend {}

fn fallback_player_status() -> Value {
    json!({
        "playbackContext": "normal-playback",
        "current": Value::Null,
        "playerState": "IDLE",
        "positionMs": 0,
        "durationMs": 0,
        "sampledAtMs": now_ms(),
        "updatedAt": now_ms(),
        "controlCapabilities": {"play": false, "pause": false, "resume": false, "seek": false, "previous": false, "next": false},
        "queueCapabilities": {"add": false, "remove": false, "move": false, "clear": false},
        "queue": {"items": [], "currentIndex": -1, "length": 0},
    })
}

#[derive(Clone)]
pub struct StageServerConfig {
    pub port: u16,
    pub token: Arc<str>,
    pub asset_dir: PathBuf,
    pub enabled: bool,
    pub mode_enabled: bool,
    pub source: Option<StageSource>,
    pub player: Arc<dyn StagePlayerBackend>,
    pub connection_file_path: Option<PathBuf>,
}

impl StageServerConfig {
    pub fn new(token: impl Into<Arc<str>>, asset_dir: impl Into<PathBuf>) -> Self {
        Self {
            port: 0,
            token: token.into(),
            asset_dir: asset_dir.into(),
            enabled: true,
            mode_enabled: true,
            source: Some(StageSource::StageApi),
            player: Arc::new(NullPlayerBackend),
            connection_file_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StageServerSnapshot {
    pub stage: StageState,
    pub active_entry_kind: Option<String>,
    pub active_session_id: Option<String>,
    pub media_audio_path: Option<PathBuf>,
    pub media_cover_path: Option<PathBuf>,
}

pub struct StageServerHandle {
    shutdown: CancellationToken,
    connection_file_path: Option<PathBuf>,
    thread: Option<thread::JoinHandle<()>>,
    port: u16,
    events: broadcast::Sender<String>,
    shared: Arc<Mutex<SharedState>>,
}

impl StageServerHandle {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn snapshot(&self) -> StageServerSnapshot {
        let state = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let assets = if state.active_entry_kind == Some("media") {
            state.active_session_id.as_ref().and_then(|id| state.assets.get(id))
        } else {
            None
        };
        StageServerSnapshot {
            stage: state.stage.clone(),
            active_entry_kind: state.active_entry_kind.map(str::to_owned),
            active_session_id: state.active_session_id.clone(),
            media_audio_path: assets.and_then(|assets| assets.audio_path.clone()),
            media_cover_path: assets.and_then(|assets| assets.cover_path.clone()),
        }
    }

    /// Player integrations publish `STATUS`, `TRACK_CHANGED`, `QUEUE_UPDATED` or `PLAYBACK_UPDATED` payloads here.
    pub fn broadcast_player_event(&self, event: &str, payload: Value) {
        let mut message = payload.as_object().cloned().unwrap_or_default();
        message.insert("event".to_owned(), json!(event));
        let _ = self.events.send(Value::Object(message).to_string());
    }

    pub fn start(config: StageServerConfig) -> io::Result<Self> {
        let listener = std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shutdown = CancellationToken::new();
        let (events, _) = broadcast::channel(64);
        let shutdown_task = shutdown.clone();
        let events_task = events.clone();
        let shared = Arc::new(Mutex::new(SharedState::default()));
        let shared_task = Arc::clone(&shared);
        let mut config = config;
        config.port = port;
        if let Some(path) = &config.connection_file_path {
            crate::write_connection_file(path, port, &config.token, std::process::id())?;
        }
        let connection_file_path = config.connection_file_path.clone();
        let thread = thread::Builder::new().name("folia-stage-server".to_owned()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(_) => return,
            };
            runtime.block_on(run_server(listener, config, shutdown_task, events_task, shared_task));
        })?;
        Ok(Self { shutdown, connection_file_path, thread: Some(thread), port, events, shared })
    }
}

impl Drop for StageServerHandle {
    fn drop(&mut self) {
        self.shutdown.cancel();
        if let Some(path) = &self.connection_file_path {
            let _ = crate::remove_connection_file(path, std::process::id());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
struct SharedState {
    stage: StageState,
    active_entry_kind: Option<&'static str>,
    active_session_id: Option<String>,
    assets: BTreeMap<String, SessionAssets>,
    asset_order: Vec<String>,
    /// Upstream `stageInputVersion`: incremented by every input push so a push
    /// whose async cover write is overtaken by a newer input fails superseded.
    input_version: u64,
}

#[derive(Clone, Default)]
struct SessionAssets {
    audio_path: Option<PathBuf>,
    audio_mime: Option<String>,
    cover_path: Option<PathBuf>,
    cover_mime: Option<String>,
}

struct Context {
    config: StageServerConfig,
    state: Arc<Mutex<SharedState>>,
    events: broadcast::Sender<String>,
    connections: std::sync::atomic::AtomicUsize,
}

async fn run_server(
    listener: std::net::TcpListener,
    config: StageServerConfig,
    shutdown: CancellationToken,
    events: broadcast::Sender<String>,
    shared: Arc<Mutex<SharedState>>,
) {
    let Ok(listener) = TcpListener::from_std(listener) else { return };
    let context = Arc::new(Context {
        config,
        state: shared,
        events,
        connections: std::sync::atomic::AtomicUsize::new(0),
    });
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            accepted = listener.accept() => {
                let Ok((stream, _peer)) = accepted else { continue };
                if context.connections.load(std::sync::atomic::Ordering::Acquire) >= MAX_CONNECTIONS {
                    drop(stream);
                    continue;
                }
                context.connections.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                let context = Arc::clone(&context);
                let shutdown_connection = shutdown.clone();
                tokio::spawn(async move {
                    let service_context = Arc::clone(&context);
                    let service = service_fn(move |request| respond(request, Arc::clone(&service_context)));
                    let mut builder = http1::Builder::new();
                    builder.timer(TokioTimer::new());
                    let connection = builder.serve_connection(TokioIo::new(stream), service).with_upgrades();
                    tokio::pin!(connection);
                    tokio::select! {
                        _ = shutdown_connection.cancelled() => {}
                        _ = &mut connection => {}
                    }
                    context.connections.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                });
            }
        }
    }
}

async fn respond(request: Request<Incoming>, context: Arc<Context>) -> Result<Response<Body>, Infallible> {
    Ok(cors(route(request, context).await))
}

async fn route(request: Request<Incoming>, context: Arc<Context>) -> Response<Body> {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    if method == Method::OPTIONS {
        return empty(StatusCode::NO_CONTENT);
    }
    if method == Method::GET && path == "/stage/health" {
        return json_response(
            StatusCode::OK,
            json!({
                "enabled": context.config.enabled,
                "modeEnabled": context.config.mode_enabled,
                "source": if context.config.mode_enabled { context.config.source } else { None },
                "port": context.config.port,
                "activeEntryKind": active_entry_kind(&context),
            }),
        );
    }
    let public_media = method == Method::GET
        && (path == "/stage/media/current/audio"
            || path == "/stage/media/current/cover"
            || path.starts_with("/stage/media/session/"));
    if !context.config.enabled {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "STAGE_DISABLED", "Stage mode is disabled.");
    }
    if public_media {
        return media_response(&path, request.headers().get(RANGE).and_then(|value| value.to_str().ok()), &context)
            .await;
    }
    if !authorized(&request, &context.config.token) {
        return error_response(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", "Unauthorized.");
    }

    if method == Method::GET && path == "/stage/player/ws" {
        return websocket_response(request, &context);
    }

    match (method, path.as_str()) {
        (Method::GET, "/stage/status") => json_response(StatusCode::OK, status_json(&context)),
        (Method::DELETE, "/stage/state") => {
            let mut state = lock_state(&context);
            state.stage = StageState::default();
            state.active_entry_kind = None;
            state.active_session_id = None;
            json_response(StatusCode::OK, status_json_locked(&context, &state))
        }
        (Method::POST, "/stage/lyrics") => respond_result(push_lyrics(request, &context).await),
        (Method::POST, "/stage/lyrics/clock") => respond_result(update_clock(request, &context).await),
        (Method::POST, "/stage/session") => respond_result(push_media_session(request, &context).await),
        (Method::GET, "/stage/player/status") => json_response(StatusCode::OK, context.config.player.status()),
        (Method::GET, "/stage/player/time") => json_response(StatusCode::OK, context.config.player.time()),
        (Method::GET, "/stage/player/queue") => {
            let query = request.uri().query().unwrap_or("");
            let limit = query_number(query, "limit").unwrap_or(100).clamp(1, 500);
            let around_current = query.split('&').any(|part| part == "around=current");
            let offset = query_number(query, "offset").unwrap_or(0);
            json_response(StatusCode::OK, context.config.player.queue(offset, limit, around_current))
        }
        (Method::POST, "/stage/player/search") | (Method::POST, "/stage/search") => {
            player_action(request, &context, PlayerAction::Search).await
        }
        (Method::POST, "/stage/player/play") | (Method::POST, "/stage/play") => {
            player_action(request, &context, PlayerAction::Play).await
        }
        (Method::POST, "/stage/player/control") => player_action(request, &context, PlayerAction::Control).await,
        (Method::POST, "/stage/player/queue") => player_action(request, &context, PlayerAction::Queue).await,
        _ => error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "Not found."),
    }
}

fn respond_result(result: Result<Value, ApiError>) -> Response<Body> {
    match result {
        Ok(value) => json_response(StatusCode::OK, value),
        Err(error) => error.response(),
    }
}

fn active_entry_kind(context: &Context) -> Option<&'static str> {
    lock_state(context).active_entry_kind
}

fn lock_state(context: &Context) -> std::sync::MutexGuard<'_, SharedState> {
    context.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_millis() as u64).unwrap_or(0)
}

fn authorized(request: &Request<Incoming>, expected: &str) -> bool {
    let header = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());
    let bearer = header.and_then(|value| value.strip_prefix("Bearer "));
    let query = request
        .uri()
        .query()
        .and_then(|query| query.split('&').find_map(|part| part.strip_prefix("token=").map(percent_decode)));
    bearer == Some(expected) || query.as_deref() == Some(expected)
}

fn percent_decode(text: &str) -> String {
    let mut output = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(value) = u8::from_str_radix(&text[index + 1..index + 3], 16)
        {
            output.push(value);
            index += 3;
            continue;
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn status_json(context: &Context) -> Value {
    let state = lock_state(context);
    status_json_locked(context, &state)
}

fn status_json_locked(context: &Context, state: &SharedState) -> Value {
    json!({
        "domain": "stage-input",
        "direction": "outside-in",
        "enabled": context.config.enabled,
        "modeEnabled": context.config.mode_enabled,
        "source": if context.config.mode_enabled { context.config.source } else { None },
        "port": context.config.port,
        "activeEntryKind": state.active_entry_kind,
        "lyricsSession": state.stage.lyrics_session,
        "mediaSession": state.stage.media_session,
    })
}

async fn read_body(request: Request<Incoming>, limit: usize) -> Result<Bytes, ApiError> {
    let mut body = request.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| ApiError::bad("INVALID_BODY", "Could not read the request body."))?;
        let Ok(data) = frame.into_data() else { continue };
        if bytes.len() + data.len() > limit {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "STAGE_BODY_TOO_LARGE",
                "Stage request body exceeded the size limit.",
            ));
        }
        bytes.extend_from_slice(&data);
    }
    Ok(Bytes::from(bytes))
}

async fn read_json(request: Request<Incoming>, code: &'static str) -> Result<Value, ApiError> {
    let bytes = read_body(request, JSON_BODY_LIMIT).await?;
    serde_json::from_slice(&bytes).map_err(|error| {
        ApiError::new(StatusCode::BAD_REQUEST, code, &format!("Failed to parse Stage JSON payload: {error}"))
    })
}

async fn push_lyrics(request: Request<Incoming>, context: &Arc<Context>) -> Result<Value, ApiError> {
    // Upstream increments `stageInputVersion` on every input push: a push whose
    // async cover write is overtaken by a newer input is torn down and fails
    // with 409 STAGE_INPUT_SUPERSEDED instead of applying stale state.
    let push_version = {
        let mut state = lock_state(context);
        state.input_version += 1;
        state.input_version
    };

    let content_type =
        request.headers().get(CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_owned();
    // The cover upload rides multipart exactly as upstream's busboy payload;
    // bytes stream into the session working directory, never memory.
    let session_id = format!("stage-{}-{}", now_ms(), std::process::id());
    let working = context.config.asset_dir.join("sessions").join(&session_id);

    let (fields, cover_file) = if content_type.contains("multipart/form-data") {
        std::fs::create_dir_all(&working)
            .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not create the Stage session directory."))?;
        let boundary = content_type
            .split("boundary=")
            .nth(1)
            .ok_or_else(|| ApiError::bad("INVALID_MULTIPART", "Multipart boundary is missing."))?;
        let parsed = parse_multipart_stream(request, boundary, &working).await?;
        let cover = parsed.files.get("coverFile").map(|file| (file.path.clone(), file.content_type.clone()));
        (parsed.fields, cover)
    } else {
        let payload = read_json(request, "INVALID_STAGE_LYRICS_JSON").await?;
        let object = payload.as_object().cloned().unwrap_or_default();
        let fields = object
            .iter()
            .filter_map(|(key, value)| {
                value
                    .as_str()
                    .map(|text| text.to_owned())
                    .or_else(|| value.as_u64().map(|n| n.to_string()))
                    .or_else(|| value.as_f64().map(|n| n.to_string()))
                    .or_else(|| value.as_bool().map(|b| b.to_string()))
                    .map(|text| (key.clone(), text))
            })
            .collect::<BTreeMap<String, String>>();
        // JSON pushes may carry the lyricSource object itself; merge it back
        // so non-string fields survive the multipart shape unification.
        let mut fields = fields;
        if let Some(source) = payload.get("lyricSource") {
            fields.insert("lyricSourceJson".to_owned(), source.to_string());
        }
        (fields, None)
    };

    let get = |key: &str| fields.get(key).cloned().filter(|value| !value.is_empty());
    let title = get("title");
    let lyric_source = fields
        .get("lyricSourceJson")
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(|value| !value.is_null());
    if lyric_source.is_none() && title.is_none() {
        let _ = std::fs::remove_dir_all(&working);
        return Err(ApiError::bad(
            "INVALID_STAGE_LYRICS",
            "Stage lyrics payload requires a parser-compatible lyricSource object, or a title for a session without lyrics.",
        ));
    }
    let sampled_at = now_ms();
    let clock = get("positionMs").and_then(|v| v.parse::<u64>().ok()).map(|position_ms| StageLyricsClock {
        position_ms,
        paused: get("paused").is_some_and(|v| v == "true"),
        sampled_at_ms: get("sampledAtMs").and_then(|v| v.parse::<u64>().ok()).unwrap_or(sampled_at),
    });

    // The supersede checkpoint upstream takes after the asynchronous cover
    // write: the file is already on disk inside the session directory here
    // (the streaming parser's write was the await point), so a newer input
    // means this push must be torn down rather than applied.
    {
        let state = lock_state(context);
        if state.input_version != push_version {
            drop(state);
            let _ = std::fs::remove_dir_all(&working);
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "STAGE_INPUT_SUPERSEDED",
                "A newer Stage input replaced this lyrics session before it was applied.",
            ));
        }
    }

    let cover_url = if cover_file.is_some() {
        let port = context.config.port;
        Some(format!("http://127.0.0.1:{port}/stage/media/session/{session_id}/cover?v={sampled_at}"))
    } else {
        get("coverUrl")
    };
    let session = StageLyricsSession {
        title,
        artist: get("artist"),
        album: get("album"),
        lyric_source,
        duration_ms: get("durationMs").and_then(|v| v.parse::<u64>().ok()),
        cover_url,
        clock,
        updated_at: sampled_at,
    };
    let mut state = lock_state(context);
    state.stage.lyrics_session = Some(session);
    state.stage.media_session = None;
    state.active_entry_kind = Some("lyrics");
    if let Some((cover_path, cover_mime)) = cover_file {
        state.active_session_id = Some(session_id.clone());
        remember_assets(
            &mut state,
            (
                session_id,
                SessionAssets { audio_path: None, audio_mime: None, cover_path: Some(cover_path), cover_mime: Some(cover_mime) },
            ),
        );
    } else {
        state.active_session_id = None;
        let _ = std::fs::remove_dir_all(&working);
    }
    let _ = context.events.send("stage-session-updated".to_owned());
    Ok(status_json_locked(context, &state))
}

async fn update_clock(request: Request<Incoming>, context: &Arc<Context>) -> Result<Value, ApiError> {
    let payload = read_json(request, "INVALID_STAGE_LYRICS_CLOCK").await?;
    let object = payload.as_object().ok_or_else(|| {
        ApiError::bad("INVALID_STAGE_LYRICS_CLOCK", "Stage lyrics clock payload must be a JSON object.")
    })?;
    let mut state = lock_state(context);
    if state.active_entry_kind != Some("lyrics") || state.stage.lyrics_session.is_none() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "STAGE_LYRICS_SESSION_INACTIVE",
            "No Stage lyrics session is active.",
        ));
    }
    let session = state.stage.lyrics_session.as_mut().ok_or_else(|| {
        ApiError::new(StatusCode::CONFLICT, "STAGE_LYRICS_SESSION_INACTIVE", "No Stage lyrics session is active.")
    })?;
    if object.get("sessionUpdatedAt").and_then(Value::as_u64).is_some_and(|updated| updated != session.updated_at) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "STAGE_LYRICS_SESSION_CHANGED",
            "The Stage lyrics session has changed.",
        ));
    }
    let Some(existing) = session.clock else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "STAGE_LYRICS_SESSION_UNCLOCKED",
            "The Stage lyrics session was pushed without positionMs, so it has no external clock.",
        ));
    };
    let clock = StageLyricsClock {
        position_ms: object.get("positionMs").and_then(Value::as_u64).unwrap_or(existing.position_ms),
        paused: object.get("paused").and_then(Value::as_bool).unwrap_or(existing.paused),
        sampled_at_ms: now_ms(),
    };
    if let Some(duration) = object.get("durationMs").and_then(Value::as_u64) {
        session.duration_ms = Some(duration);
    }
    session.clock = Some(clock);
    Ok(json!({
        "domain": "stage-input",
        "direction": "outside-in",
        "sessionUpdatedAt": session.updated_at,
        "clock": clock,
        "durationMs": session.duration_ms,
    }))
}

struct ParsedUpload {
    fields: BTreeMap<String, String>,
    files: BTreeMap<String, UploadedFile>,
}

struct UploadedFile {
    path: PathBuf,
    content_type: String,
}

async fn push_media_session(request: Request<Incoming>, context: &Arc<Context>) -> Result<Value, ApiError> {
    {
        let mut state = lock_state(context);
        state.input_version += 1;
    }
    let content_type =
        request.headers().get(CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_owned();
    let session_id = format!("stage-{}-{}", now_ms(), std::process::id());
    let working = context.config.asset_dir.join("sessions").join(&session_id);
    std::fs::create_dir_all(&working)
        .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not create the Stage session directory."))?;
    let parsed = if content_type.contains("multipart/form-data") {
        let boundary = content_type
            .split("boundary=")
            .nth(1)
            .ok_or_else(|| ApiError::bad("INVALID_MULTIPART", "Multipart boundary is missing."))?;
        parse_multipart_stream(request, boundary, &working).await?
    } else {
        let payload = read_json(request, "INVALID_STAGE_JSON").await?;
        let object = payload.as_object().cloned().unwrap_or_default();
        ParsedUpload {
            fields: object
                .iter()
                .filter_map(|(key, value)| value.as_str().map(|text| (key.clone(), text.to_owned())))
                .collect(),
            files: BTreeMap::new(),
        }
    };
    let result = build_media_session(parsed, session_id.clone(), context.config.port).await;
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&working);
    }
    let (session, assets) = result?;
    let mut state = lock_state(context);
    state.stage.lyrics_session = None;
    state.stage.media_session = Some(session);
    state.active_entry_kind = Some("media");
    state.active_session_id = Some(session_id.clone());
    remember_assets(&mut state, (session_id, assets));
    Ok(status_json_locked(context, &state))
}

#[derive(Default)]
struct EmbeddedAudioMetadata {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration_ms: Option<u64>,
    lyrics: Option<String>,
    cover: Option<(Vec<u8>, Option<String>)>,
}

fn clean_tag_text(value: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    value.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

fn format_lrc_timestamp(timestamp_ms: u32) -> String {
    let minutes = timestamp_ms / 60000;
    let seconds = (timestamp_ms % 60000) / 1000;
    let centiseconds = (timestamp_ms % 1000) / 10;
    format!("[{minutes:02}:{seconds:02}.{centiseconds:02}]")
}

/// Upstream `syncTextToLrc`: milliseconds-only SYLT entries become ordinary timestamped LRC lines.
fn sync_text_to_lrc(frame: &lofty::id3::v2::SynchronizedTextFrame<'_>) -> Option<String> {
    if frame.timestamp_format != lofty::id3::v2::TimestampFormat::MS
        || frame.content_type != lofty::id3::v2::SyncTextContentType::Lyrics
    {
        return None;
    }
    let lines = frame
        .content
        .iter()
        .filter_map(|(timestamp, text)| {
            let text = text.trim();
            (!text.is_empty()).then(|| format!("{}{text}", format_lrc_timestamp(*timestamp)))
        })
        .collect::<Vec<_>>();
    (!lines.is_empty()).then(|| format!("{}
", lines.join("
")))
}

fn has_lrc_timeline(text: &str) -> bool {
    text.lines().any(|line| {
        let bytes = line.as_bytes();
        bytes.len() >= 10
            && bytes[0] == b'['
            && bytes[1].is_ascii_digit()
            && bytes[2].is_ascii_digit()
            && bytes[3] == b':'
            && bytes[4].is_ascii_digit()
            && bytes[5].is_ascii_digit()
            && (bytes[6] == b'.' || bytes[6] == b':')
    })
}

fn sylt_translation(language: [u8; 3], description: Option<&str>) -> bool {
    let description = description.unwrap_or_default().to_lowercase();
    language.eq_ignore_ascii_case(b"chi")
        || language.eq_ignore_ascii_case(b"zho")
        || description.contains("trans")
        || description.contains("翻译")
        || description.contains("译文")
}

fn syncsafe(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 4 || bytes.iter().any(|byte| byte & 0x80 != 0) { return None; }
    Some(((bytes[0] as usize) << 21) | ((bytes[1] as usize) << 14) | ((bytes[2] as usize) << 7) | bytes[3] as usize)
}

/// Reads SYLT frames directly from the leading ID3v2 tag. Lofty deliberately keeps SYLT as a
/// binary frame in its generic tag conversion, so `TagItem` alone never exposes its timestamps.
fn embedded_sylt_candidates(path: &Path) -> Vec<(String, bool, bool)> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" || !matches!(bytes[3], 3 | 4) { return Vec::new(); }
    let version = bytes[3];
    let Some(tag_size) = syncsafe(&bytes[6..10]) else { return Vec::new() };
    let tag_end = 10usize.saturating_add(tag_size).min(bytes.len());
    let mut at = 10usize;
    let mut out = Vec::new();
    while at + 10 <= tag_end {
        let id = &bytes[at..at + 4];
        if id.iter().all(|byte| *byte == 0) { break; }
        let size = if version == 4 {
            syncsafe(&bytes[at + 4..at + 8])
        } else {
            Some(u32::from_be_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize)
        };
        let Some(size) = size else { break };
        let payload_start = at + 10;
        let payload_end = payload_start.saturating_add(size).min(tag_end);
        if id == b"SYLT" && size > 0 && payload_end == payload_start + size {
            if let Ok(frame) = lofty::id3::v2::SynchronizedTextFrame::parse(
                &bytes[payload_start..payload_end],
                lofty::id3::v2::FrameFlags::default(),
            ) && let Some(text) = sync_text_to_lrc(&frame) {
                out.push((text, sylt_translation(frame.language, frame.description.as_deref()), true));
            }
        }
        at = payload_start.saturating_add(size);
        if size == 0 { break; }
    }
    out
}

fn lyric_candidate(item: &lofty::tag::TagItem) -> Option<(String, bool, bool)> {
    if !matches!(item.key(), lofty::tag::ItemKey::Lyrics | lofty::tag::ItemKey::UnsyncLyrics) {
        return None;
    }
    let text = item.value().text()?.replace("\r\n", "\n").replace('\r', "\n").trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let description = item.description().to_lowercase();
    let translation = item.lang().eq_ignore_ascii_case(b"chi")
        || item.lang().eq_ignore_ascii_case(b"zho")
        || description.contains("trans")
        || description.contains("翻译")
        || description.contains("译文");
    let timed = has_lrc_timeline(&text);
    Some((text, translation, timed))
}

fn embedded_audio_metadata(path: &Path) -> Result<EmbeddedAudioMetadata, String> {
    let file = lofty::read_from_path(path).map_err(|error| error.to_string())?;
    let mut result = EmbeddedAudioMetadata {
        duration_ms: Some(file.properties().duration().as_millis() as u64).filter(|duration| *duration > 0),
        ..EmbeddedAudioMetadata::default()
    };
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        result.title = clean_tag_text(tag.title());
        result.artist = clean_tag_text(tag.artist());
        result.album = clean_tag_text(tag.album());
        let pictures = tag.pictures();
        if let Some(picture) = pictures
            .iter()
            .find(|picture| picture.pic_type() == lofty::picture::PictureType::CoverFront)
            .or_else(|| pictures.first())
            .filter(|picture| !picture.data().is_empty())
        {
            result.cover = Some((picture.data().to_vec(), picture.mime_type().map(|mime| mime.to_string())));
        }
    }
    let mut candidates = embedded_sylt_candidates(path);
    for tag in file.tags() {
        candidates.extend(tag.items().filter_map(lyric_candidate));
    }
    let original = candidates.iter().filter(|(_, translation, _)| !*translation).collect::<Vec<_>>();
    let selected = if let Some((text, _, _)) = original.iter().find(|(_, _, enhanced)| *enhanced) {
        Some(text.clone())
    } else if let Some((text, _, _)) = original.first() {
        Some(text.clone())
    } else {
        candidates
            .iter()
            .find(|(_, _, enhanced)| *enhanced)
            .or_else(|| candidates.first())
            .map(|(text, _, _)| text.clone())
    };
    result.lyrics = selected;
    Ok(result)
}

fn decode_stage_lyrics(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode_without_bom_handling(&bytes[bom_len..]).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::GB18030.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

fn stage_lyrics_format(text: &str) -> Option<String> {
    let format = match folia_lyrics::Format::detect(text) {
        folia_lyrics::Format::Lrc => "lrc",
        folia_lyrics::Format::EnhancedLrc => "enhanced-lrc",
        folia_lyrics::Format::Vtt => "vtt",
        folia_lyrics::Format::Ttml => "ttml",
        folia_lyrics::Format::Yrc => "yrc",
        folia_lyrics::Format::Qrc | folia_lyrics::Format::Krc => "qrc",
    };
    Some(format.to_owned())
}

async fn build_media_session(
    upload: ParsedUpload,
    session_id: String,
    port: u16,
) -> Result<(StageMediaSession, SessionAssets), ApiError> {
    let fields = upload.fields;
    let audio_url = fields.get("audioUrl").cloned().filter(|value| !value.is_empty());
    let audio_file = upload.files.get("audioFile");
    if audio_url.is_some() == audio_file.is_some() {
        return Err(ApiError::bad(
            "INVALID_AUDIO_SOURCE",
            "Provide exactly one audio source: either audioUrl or audioFile.",
        ));
    }
    if fields.get("lyricsText").is_some_and(|text| !text.is_empty()) && upload.files.contains_key("lyricsFile") {
        return Err(ApiError::bad(
            "INVALID_LYRICS_SOURCE",
            "Provide at most one standalone lyrics source: either lyricsText or lyricsFile.",
        ));
    }
    let embedded = if let Some(audio_file) = audio_file {
        let path = audio_file.path.clone();
        match tokio::task::spawn_blocking(move || embedded_audio_metadata(&path)).await {
            Ok(Ok(metadata)) => Some(metadata),
            Ok(Err(reason)) => {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "AUDIO_METADATA_PARSE_FAILED",
                    &format!("Failed to parse uploaded audio metadata: {reason}"),
                ));
            }
            Err(_) => {
                return Err(ApiError::internal("AUDIO_METADATA_PARSE_FAILED", "Failed to parse uploaded audio metadata."));
            }
        }
    } else {
        None
    };
    let cover_file = upload.files.get("coverFile");
    let cover_url = fields.get("coverUrl").cloned().filter(|value| !value.is_empty());
    let updated_at = now_ms();
    let audio_src = audio_url
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}/stage/media/current/audio?v={updated_at}"));
    let mut cover_path = cover_file.map(|file| file.path.clone());
    let mut cover_mime = cover_file.map(|file| file.content_type.clone());
    let resolved_cover_url = if cover_file.is_some() {
        Some(format!("http://127.0.0.1:{port}/stage/media/session/{session_id}/cover?v={updated_at}"))
    } else if let Some((bytes, mime)) = embedded.as_ref().and_then(|metadata| metadata.cover.clone()) {
        let extension = mime
            .as_deref()
            .and_then(|mime| mime.rsplit('/').next())
            .map(sanitize_component)
            .filter(|extension| extension != "file")
            .unwrap_or_else(|| "bin".to_owned());
        let Some(path) = audio_file.and_then(|file| file.path.parent()).map(|dir| dir.join(format!("embedded-cover.{extension}"))) else {
            return Err(ApiError::internal("SESSION_COMMIT_FAILED", "Could not place embedded cover art."));
        };
        std::fs::write(&path, bytes)
            .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not write embedded cover art."))?;
        cover_path = Some(path);
        cover_mime = mime;
        Some(format!("http://127.0.0.1:{port}/stage/media/session/{session_id}/cover?v={updated_at}"))
    } else {
        cover_url
    };
    let mut lyrics_text = fields.get("lyricsText").cloned().filter(|value| !value.is_empty());
    if lyrics_text.is_none()
        && let Some(lyrics_file) = upload.files.get("lyricsFile")
    {
        lyrics_text = std::fs::read(&lyrics_file.path)
            .ok()
            .map(|bytes| decode_stage_lyrics(&bytes).trim().to_owned())
            .filter(|text| !text.is_empty());
    }
    if lyrics_text.is_none() {
        lyrics_text = embedded.as_ref().and_then(|metadata| metadata.lyrics.clone());
    }
    let requested_format = fields.get("lyricsFormat").cloned().filter(|value| !value.is_empty());
    if requested_format
        .as_deref()
        .is_some_and(|format| !matches!(format, "lrc" | "enhanced-lrc" | "vtt" | "ttml" | "yrc" | "qrc"))
    {
        return Err(ApiError::bad("INVALID_LYRICS_FORMAT", "Invalid lyricsFormat."));
    }
    let lyrics_format = lyrics_text.as_deref().and_then(|text| requested_format.or_else(|| stage_lyrics_format(text)));
    let session = StageMediaSession {
        id: session_id,
        title: fields
            .get("title")
            .cloned()
            .filter(|value| !value.is_empty())
            .or_else(|| embedded.as_ref().and_then(|metadata| metadata.title.clone()))
            .unwrap_or_else(|| "Stage Session".to_owned()),
        artist: fields
            .get("artist")
            .cloned()
            .filter(|value| !value.is_empty())
            .or_else(|| embedded.as_ref().and_then(|metadata| metadata.artist.clone()))
            .unwrap_or_else(|| "Stage".to_owned()),
        album: fields
            .get("album")
            .cloned()
            .filter(|value| !value.is_empty())
            .or_else(|| embedded.as_ref().and_then(|metadata| metadata.album.clone())),
        duration_ms: embedded.as_ref().and_then(|metadata| metadata.duration_ms),
        cover_url: resolved_cover_url.clone(),
        cover_art_url: resolved_cover_url,
        audio_url,
        audio_src,
        audio_mime_type: audio_file.map(|file| file.content_type.clone()),
        cover_mime_type: cover_mime.clone(),
        lyrics_text,
        lyrics_format,
        updated_at,
    };
    let assets = SessionAssets {
        audio_path: audio_file.map(|file| file.path.clone()),
        audio_mime: audio_file.map(|file| file.content_type.clone()),
        cover_path,
        cover_mime,
    };
    Ok((session, assets))
}

fn remember_assets(state: &mut SharedState, (session_id, assets): (String, SessionAssets)) {
    state.assets.insert(session_id.clone(), assets);
    state.asset_order.push(session_id);
    while state.asset_order.len() > SESSION_RETENTION_LIMIT {
        let old = state.asset_order.remove(0);
        if let Some(assets) = state.assets.remove(&old) {
            for path in [assets.audio_path, assets.cover_path].into_iter().flatten() {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::remove_dir_all(parent);
                }
            }
        }
    }
}

fn multipart_error(error: multer::Error) -> ApiError {
    ApiError::bad("INVALID_MULTIPART", &format!("Could not parse the multipart payload: {error}"))
}

fn multipart_too_many(code: &'static str, message: &'static str) -> ApiError {
    ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, code, message)
}

/// Streams multipart file parts directly into the session directory. Fields remain memory-resident because
/// they are capped at two MiB; audio files may reach the upstream one-gibibyte contract without a matching allocation.
async fn parse_multipart_stream(
    request: Request<Incoming>,
    boundary: &str,
    working: &Path,
) -> Result<ParsedUpload, ApiError> {
    let boundary = boundary.trim().trim_matches('"');
    if boundary.is_empty() || boundary.len() > 200 {
        return Err(ApiError::bad("INVALID_MULTIPART", "Multipart boundary is invalid."));
    }
    let mut multipart = multer::Multipart::new(request.into_body().into_data_stream(), boundary);
    let mut fields = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut parts = 0_usize;
    let mut file_count = 0_usize;
    let mut field_count = 0_usize;

    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        parts += 1;
        if parts > MULTIPART_PART_COUNT_LIMIT {
            return Err(multipart_too_many("STAGE_MULTIPART_TOO_MANY_PARTS", "Too many multipart parts."));
        }
        let name = field
            .name()
            .map(str::to_owned)
            .ok_or_else(|| ApiError::bad("INVALID_MULTIPART", "Multipart field name is missing."))?;
        if name.len() > 100 {
            return Err(ApiError::bad("INVALID_MULTIPART", "Multipart field name is too long."));
        }
        let mime = field.content_type().map(|mime| mime.to_string()).unwrap_or_else(|| "application/octet-stream".to_owned());

        if let Some(filename) = field.file_name().map(str::to_owned) {
            file_count += 1;
            if file_count > MULTIPART_FILE_COUNT_LIMIT {
                return Err(multipart_too_many("STAGE_FILE_TOO_MANY", "Too many multipart files."));
            }
            let safe_field = sanitize_component(&name);
            let safe_name = sanitize_component(
                Path::new(&filename).file_name().and_then(|name| name.to_str()).unwrap_or(&safe_field),
            );
            let path = working.join(format!("{safe_field}-{file_count}-{safe_name}"));
            let mut output = tokio::fs::File::create(&path)
                .await
                .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not write a staged upload."))?;
            let mut written = 0_u64;
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                written = written.saturating_add(chunk.len() as u64);
                if written > MULTIPART_FILE_LIMIT {
                    drop(output);
                    let _ = tokio::fs::remove_file(&path).await;
                    return Err(multipart_too_many("STAGE_FILE_TOO_LARGE", "A multipart file exceeded the size limit."));
                }
                output
                    .write_all(&chunk)
                    .await
                    .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not write a staged upload."))?;
            }
            output
                .flush()
                .await
                .map_err(|_| ApiError::internal("SESSION_COMMIT_FAILED", "Could not finish a staged upload."))?;
            files.insert(name, UploadedFile { path, content_type: mime });
        } else {
            field_count += 1;
            if field_count > MULTIPART_FIELD_COUNT_LIMIT {
                return Err(multipart_too_many("STAGE_FIELD_TOO_MANY", "Too many multipart fields."));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                if bytes.len() + chunk.len() > MULTIPART_FIELD_LIMIT {
                    return Err(multipart_too_many("STAGE_FIELD_TOO_LARGE", "A multipart field exceeded the size limit."));
                }
                bytes.extend_from_slice(&chunk);
            }
            fields.insert(name, String::from_utf8_lossy(&bytes).trim().to_owned());
        }
    }

    if fields.is_empty() && files.is_empty() {
        return Err(ApiError::bad("INVALID_MULTIPART", "The multipart payload is empty."));
    }
    Ok(ParsedUpload { fields, files })
}

fn sanitize_component(text: &str) -> String {
    let cleaned: String =
        text.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') { character } else { '_' }
            })
            .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." { "file".to_owned() } else { cleaned }
}

async fn media_response(path: &str, range: Option<&str>, context: &Arc<Context>) -> Response<Body> {
    let (file_path, mime) = {
        let state = lock_state(context);
        let active_assets = state.active_session_id.as_ref().and_then(|session| state.assets.get(session));
        if path == "/stage/media/current/audio" {
            active_assets.map(|assets| (assets.audio_path.clone(), assets.audio_mime.clone())).unwrap_or_default()
        } else if path == "/stage/media/current/cover" {
            active_assets.map(|assets| (assets.cover_path.clone(), assets.cover_mime.clone())).unwrap_or_default()
        } else if let Some(rest) = path.strip_prefix("/stage/media/session/") {
            let session = rest.split('/').next().unwrap_or("");
            let kind = rest.split('/').nth(1).unwrap_or("");
            let assets = state.assets.get(session);
            if kind == "cover" {
                assets.map(|assets| (assets.cover_path.clone(), assets.cover_mime.clone())).unwrap_or_default()
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    };
    let Some(file_path) = file_path else {
        return error_response(StatusCode::NOT_FOUND, "STAGE_MEDIA_MISSING", "No uploaded stage media is available.");
    };
    file_response(&file_path, mime.as_deref().unwrap_or("application/octet-stream"), range).await
}

async fn file_response(path: &Path, mime: &str, range_header: Option<&str>) -> Response<Body> {
    let path_buf = path.to_path_buf();
    let opened = tokio::task::spawn_blocking(move || {
        let metadata = std::fs::metadata(&path_buf).ok()?;
        let file = std::fs::File::open(&path_buf).ok()?;
        Some((file, metadata.len()))
    })
    .await
    .ok()
    .flatten();
    let Some((file, length)) = opened else {
        return error_response(StatusCode::NOT_FOUND, "STAGE_MEDIA_MISSING", "No uploaded stage media is available.");
    };
    if length == 0 {
        return error_response(StatusCode::NOT_FOUND, "STAGE_MEDIA_MISSING", "No uploaded stage media is available.");
    }
    let range = match range_header {
        Some(header) => match parse_byte_range(header, length) {
            Ok(range) => range,
            Err(()) => {
                return error_response(
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    "INVALID_RANGE",
                    "Requested range is outside the file.",
                );
            }
        },
        None => None,
    };
    let (start, end, partial) = range.map_or((0, length - 1, false), |(start, end)| (start, end, true));
    let mut response = Response::new(file_body(file, start, end));
    *response.status_mut() = if partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    if let Ok(value) = hyper::header::HeaderValue::from_str(mime) {
        response.headers_mut().insert(CONTENT_TYPE, value);
    }
    response.headers_mut().insert(ACCEPT_RANGES, hyper::header::HeaderValue::from_static("bytes"));
    response.headers_mut().insert(CONTENT_LENGTH, hyper::header::HeaderValue::from(end - start + 1));
    if partial && let Ok(value) = hyper::header::HeaderValue::from_str(&format!("bytes {start}-{end}/{length}")) {
        response.headers_mut().insert(CONTENT_RANGE, value);
    }
    response
}

fn parse_byte_range(header: &str, length: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = header.strip_prefix("bytes=") else { return Ok(None) };
    if spec.contains(',') {
        return Err(());
    }
    let (start, end) = spec.trim().split_once('-').ok_or(())?;
    let number = |value: &str| {
        let value = value.trim();
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            None
        } else {
            value.parse::<u64>().ok()
        }
    };
    if start.trim().is_empty() {
        let suffix = number(end).ok_or(())?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(Some((length.saturating_sub(suffix), length - 1)));
    }
    let start = number(start).ok_or(())?;
    let end = if end.trim().is_empty() { length - 1 } else { number(end).ok_or(())?.min(length - 1) };
    if start >= length || end < start {
        return Err(());
    }
    Ok(Some((start, end)))
}

fn file_body(file: std::fs::File, start: u64, end: u64) -> Body {
    const CHUNK: u64 = 64 * 1024;
    let stream = futures_util::stream::unfold((file, start, end), |(file, position, end)| async move {
        if position > end {
            return None;
        }
        let amount = ((end - position + 1).min(CHUNK)) as usize;
        let read = tokio::task::spawn_blocking(move || {
            use std::io::{Read as _, Seek as _, SeekFrom};
            let mut file = file;
            let mut buffer = vec![0_u8; amount];
            let result = file.seek(SeekFrom::Start(position)).and_then(|_| file.read(&mut buffer));
            (file, buffer, result)
        })
        .await
        .ok()?;
        let (file, mut buffer, result) = read;
        let count = result.ok()?;
        if count == 0 {
            return None;
        }
        buffer.truncate(count);
        Some((Ok::<_, Infallible>(hyper::body::Frame::data(Bytes::from(buffer))), (file, position + count as u64, end)))
    });
    BodyExt::boxed(StreamBody::new(stream))
}

#[derive(Clone, Copy)]
enum PlayerAction {
    Search,
    Play,
    Control,
    Queue,
}

async fn player_action(request: Request<Incoming>, context: &Arc<Context>, action: PlayerAction) -> Response<Body> {
    let deprecated = matches!(request.uri().path(), "/stage/search" | "/stage/play");
    let payload = match read_json(request, "INVALID_STAGE_PLAYER_JSON").await {
        Ok(payload) => payload,
        Err(error) => return error.response(),
    };
    let result = match action {
        PlayerAction::Search => context.config.player.search(&payload).await,
        PlayerAction::Play => context.config.player.play(&payload).await,
        PlayerAction::Control => context.config.player.control(&payload).await,
        PlayerAction::Queue => context.config.player.queue_operation(&payload).await,
    };
    match result {
        Ok(mut value) => {
            if deprecated {
                value["deprecated"] = Value::Bool(true);
            }
            json_response(StatusCode::OK, value)
        }
        Err(error) => error_response(error.status, &error.code, &error.message),
    }
}

fn websocket_response(request: Request<Incoming>, context: &Arc<Context>) -> Response<Body> {
    let key = request.headers().get("sec-websocket-key").and_then(|value| value.to_str().ok()).map(str::to_owned);
    let Some(key) = key else {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_WEBSOCKET", "Missing WebSocket key.");
    };
    let mut response = empty(StatusCode::SWITCHING_PROTOCOLS);
    let accept = websocket_accept(&key);
    let headers = response.headers_mut();
    headers.insert("upgrade", hyper::header::HeaderValue::from_static("websocket"));
    headers.insert("connection", hyper::header::HeaderValue::from_static("Upgrade"));
    if let Ok(value) = hyper::header::HeaderValue::from_str(&accept) {
        headers.insert("sec-websocket-accept", value);
    }
    let events = context.events.clone();
    let initial = context.config.player.status();
    tokio::spawn(async move {
        let Ok(upgraded) = hyper::upgrade::on(request).await else { return };
        let socket = tokio_tungstenite::WebSocketStream::from_raw_socket(
            TokioIo::new(upgraded),
            tokio_tungstenite::tungstenite::protocol::Role::Server,
            None,
        )
        .await;
        let (mut write, mut read) = socket.split();
        let mut receiver = events.subscribe();
        let mut initial_message = initial.as_object().cloned().unwrap_or_default();
        initial_message.insert("event".to_owned(), json!("STATUS"));
        let initial = Value::Object(initial_message).to_string();
        if write.send(tokio_tungstenite::tungstenite::Message::Text(initial.into())).await.is_err() {
            return;
        }
        loop {
            tokio::select! {
                incoming = read.next() => {
                    match incoming {
                        Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) | None => break,
                        Some(Ok(_)) => {}
                        Some(Err(_)) => break,
                    }
                }
                outgoing = receiver.recv() => {
                    match outgoing {
                        Ok(text) => {
                            if write.send(tokio_tungstenite::tungstenite::Message::Text(text.into())).await.is_err() { break }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });
    response
}

fn websocket_accept(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &input);
    base64::engine::general_purpose::STANDARD.encode(digest.as_ref())
}

fn text_field(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

fn query_number(query: &str, key: &str) -> Option<usize> {
    query.split('&').find_map(|part| part.strip_prefix(&format!("{key}=")).and_then(|value| value.parse().ok()))
}

fn empty(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::new()).boxed());
    *response.status_mut() = status;
    response
}

fn json_response(status: StatusCode, body: Value) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())).boxed());
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, hyper::header::HeaderValue::from_static("application/json; charset=utf-8"));
    response
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response<Body> {
    json_response(status, json!({"error": message, "code": code}))
}

fn cors(mut response: Response<Body>) -> Response<Body> {
    let headers = response.headers_mut();
    headers.insert("access-control-allow-origin", hyper::header::HeaderValue::from_static("*"));
    headers.insert(
        "access-control-allow-headers",
        hyper::header::HeaderValue::from_static("Authorization, Content-Type, Range"),
    );
    headers
        .insert("access-control-allow-methods", hyper::header::HeaderValue::from_static("GET, POST, DELETE, OPTIONS"));
    response
}

struct ApiError {
    status: StatusCode,
    code: String,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &str, message: &str) -> Self {
        Self { status, code: code.to_owned(), message: message.to_owned() }
    }
    fn bad(code: &str, message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }
    fn internal(code: &str, message: &str) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, code, message)
    }
    fn response(&self) -> Response<Body> {
        error_response(self.status, &self.code, &self.message)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn byte_ranges_are_inclusive_and_bounded() {
        assert_eq!(parse_byte_range("bytes=0-99", 1000), Ok(Some((0, 99))));
        assert_eq!(parse_byte_range("bytes=900-", 1000), Ok(Some((900, 999))));
        assert_eq!(parse_byte_range("bytes=-100", 1000), Ok(Some((900, 999))));
        assert_eq!(parse_byte_range("bytes=1000-", 1000), Err(()));
        assert_eq!(parse_byte_range("bytes=10-2", 1000), Err(()));
    }

    #[test]
    fn multipart_paths_and_field_names_are_sanitised() {
        assert_eq!(sanitize_component("../evil\\name"), ".._evil_name");
        assert_eq!(sanitize_component(".."), "file");
    }
}


#[cfg(test)]
mod sylt_tests {
    use super::*;

    fn sylt_payload(entries: &[(u32, &str)]) -> Vec<u8> {
        let mut payload = vec![0, b'e', b'n', b'g', 2, 1, 0];
        for (time, text) in entries {
            payload.extend_from_slice(text.as_bytes());
            payload.push(0);
            payload.extend_from_slice(&time.to_be_bytes());
        }
        payload
    }

    #[test]
    fn sylt_payload_converts_millisecond_entries_to_lrc() {
        let frame = lofty::id3::v2::SynchronizedTextFrame::parse(
            &sylt_payload(&[(650, "hello"), (12_340, "world")]),
            lofty::id3::v2::FrameFlags::default(),
        )
        .unwrap();
        assert_eq!(sync_text_to_lrc(&frame).as_deref(), Some("[00:00.65]hello
[00:12.34]world
"));
    }

    #[test]
    fn raw_id3v24_scanner_reads_only_sylt_frames() {
        let payload = sylt_payload(&[(1000, "line")]);
        let mut file = b"ID3      ".to_vec();
        let frame_size = payload.len() + 10;
        file[6] = ((frame_size >> 21) & 0x7f) as u8;
        file[7] = ((frame_size >> 14) & 0x7f) as u8;
        file[8] = ((frame_size >> 7) & 0x7f) as u8;
        file[9] = (frame_size & 0x7f) as u8;
        file.extend_from_slice(b"SYLT");
        file.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        file.extend_from_slice(&[0, 0]);
        file.extend_from_slice(&payload);
        let path = std::env::temp_dir().join(format!("folia-stage-sylt-{}.mp3", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let candidates = embedded_sylt_candidates(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].0.contains("[00:01.00]line"));
        assert!(candidates[0].2);
    }
}
