// Host-backed Stage player surface. Reads are shared snapshots; mutations cross a channel
// owned by the app frame loop, mirroring upstream's main-process-to-renderer requests.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde_json::{Value, json};

pub type StagePlayerReply = tokio::sync::oneshot::Sender<Result<Value, String>>;

pub enum StageProviderLookupResult {
    Play { result: Result<Option<folia_core::Track>, String>, append_to_queue: bool, payload: Value, reply: StagePlayerReply },
    Queue { result: Result<Vec<folia_core::Track>, String>, action: String, payload: Value, reply: StagePlayerReply },
}

pub enum StagePlayerCommand {
    Control { action: String, position_ms: Option<u64>, reply: StagePlayerReply },
    Queue { payload: Value, reply: StagePlayerReply },
    Search { payload: Value, reply: StagePlayerReply },
    Play { payload: Value, reply: StagePlayerReply },
}

#[derive(Clone)]
pub struct RuneStagePlayerBackend {
    snapshot: Arc<Mutex<Value>>,
    commands: mpsc::Sender<StagePlayerCommand>,
}

impl RuneStagePlayerBackend {
    pub fn channel() -> (Self, mpsc::Receiver<StagePlayerCommand>) {
        let (commands, receiver) = mpsc::channel();
        (Self { snapshot: Arc::new(Mutex::new(Value::Null)), commands }, receiver)
    }

    pub fn publish(&self, snapshot: Value) {
        *self.snapshot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = snapshot;
    }

    pub fn snapshot(&self) -> Value {
        self.snapshot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

use hyper::StatusCode;
use folia_stage::{StageBackendError, StagePlayerBackend};

fn error(status: StatusCode, code: &str, message: &str) -> StageBackendError {
    StageBackendError { status, code: code.to_owned(), message: message.to_owned() }
}

fn invalid(code: &str, message: &str) -> StageBackendError {
    error(StatusCode::BAD_REQUEST, code, message)
}

fn timeout_error() -> StageBackendError {
    error(StatusCode::GATEWAY_TIMEOUT, "STAGE_PLAYER_REQUEST_TIMEOUT", "Stage player request timed out.")
}

fn rejected(code: &str, message: String) -> StageBackendError {
    error(StatusCode::BAD_GATEWAY, code, &message)
}

async fn wait_reply(rx: tokio::sync::oneshot::Receiver<Result<Value, String>>, reject_code: &'static str) -> Result<Value, StageBackendError> {
    match tokio::time::timeout(Duration::from_millis(10_000), rx).await {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(message))) => Err(rejected(reject_code, message)),
        Ok(Err(_)) => Err(error(StatusCode::SERVICE_UNAVAILABLE, "STAGE_PLAYER_UNAVAILABLE", "No Stage player backend is connected.")),
        Err(_) => Err(timeout_error()),
    }
}


fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}

fn integer_number(value: &Value, fallback: f64) -> f64 {
    value.as_f64().filter(|number| number.is_finite()).unwrap_or(fallback).floor()
}

fn integer_json(value: f64) -> Value {
    if value.is_finite() && value.abs() <= 9_007_199_254_740_992.0 { json!(value as i64) } else { json!(value) }
}

fn queue_key(snapshot: &Value) -> String {
    snapshot
        .pointer("/queue/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| item.get("queueItemId").and_then(Value::as_str).unwrap_or(""))
                .collect::<Vec<_>>()
                .join("|")
        })
        .unwrap_or_default()
}

fn queue_revision(snapshot: &Value) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, queue_key(snapshot).as_bytes());
    digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn stage_queue_summary(snapshot: &Value) -> Value {
    let queue = snapshot.get("queue").cloned().unwrap_or_else(|| json!({}));
    let length = queue
        .get("length")
        .and_then(Value::as_f64)
        .or_else(|| queue.get("items").and_then(Value::as_array).map(|items| items.len() as f64))
        .unwrap_or(0.0)
        .max(0.0)
        .floor();
    json!({
        "currentIndex": integer_json(integer_number(queue.get("currentIndex").unwrap_or(&Value::Null), -1.0)),
        "length": integer_json(length),
        "revision": queue_revision(snapshot),
    })
}

fn normalized_status(snapshot: &Value) -> Value {
    let sampled_at = now_ms();
    let mut position = snapshot.get("positionMs").and_then(Value::as_f64).unwrap_or(0.0);
    if snapshot.get("playerState").and_then(Value::as_str) == Some("PLAYING")
        && let Some(published_at) = snapshot.get("sampledAtMs").and_then(Value::as_f64).filter(|value| value.is_finite())
    {
        position += (sampled_at - published_at).max(0.0);
    }
    let duration = integer_number(snapshot.get("durationMs").unwrap_or(&Value::Null), 0.0).max(0.0);
    position = position.max(0.0).floor();
    if duration > 0.0 { position = position.min(duration); }
    json!({
        "domain": "player-playback",
        "direction": "inside-out",
        "playbackContext": snapshot.get("playbackContext").cloned().unwrap_or(Value::Null),
        "current": snapshot.get("current").cloned().unwrap_or(Value::Null),
        "playerState": snapshot.get("playerState").cloned().unwrap_or_else(|| json!("IDLE")),
        "positionMs": integer_json(position),
        "durationMs": integer_json(duration),
        "sampledAtMs": integer_json(sampled_at),
        "updatedAt": snapshot.get("updatedAt").cloned().unwrap_or(Value::Null),
        "controlCapabilities": snapshot.get("controlCapabilities").cloned().unwrap_or(Value::Null),
        "queueCapabilities": snapshot.get("queueCapabilities").cloned().unwrap_or(Value::Null),
        "queue": stage_queue_summary(snapshot),
    })
}

fn capability(status: &Value, group: &str, key: &str) -> bool {
    status.get(group).and_then(|capabilities| capabilities.get(key)).and_then(Value::as_bool).unwrap_or(false)
}

fn unsupported_control(action: &str, playback_context: &Value) -> StageBackendError {
    error(StatusCode::CONFLICT, "STAGE_PLAYER_CONTROL_UNSUPPORTED", "Control action is not supported in the current playback context.")
}

fn unsupported_queue(action: &str, playback_context: &Value) -> StageBackendError {
    error(StatusCode::CONFLICT, "STAGE_PLAYER_QUEUE_UNSUPPORTED", "Queue action is not supported in the current playback context.")
}

fn control_capability_key(action: &str) -> Option<&'static str> {
    match action {
        "next" => Some("next"),
        "prev" => Some("previous"),
        "pause" => Some("pause"),
        "resume" => Some("resume"),
        "seek" => Some("seek"),
        _ => None,
    }
}

fn queue_capability_key(action: &str) -> Option<&'static str> {
    match action {
        "append" => Some("append"),
        "insert-next" => Some("insertNext"),
        "remove" => Some("remove"),
        "move" => Some("move"),
        "select" => Some("select"),
        "clear" => Some("clear"),
        _ => None,
    }
}

impl StagePlayerBackend for RuneStagePlayerBackend {
    fn status(&self) -> Value {
        let snapshot = self.snapshot();
        let snapshot = if snapshot.is_null() { fallback_status() } else { snapshot };
        normalized_status(&snapshot)
    }

    fn time(&self) -> Value {
        let status = self.status();
        json!({
            "domain": "player-playback",
            "direction": "inside-out",
            "playbackContext": status.get("playbackContext").cloned().unwrap_or(Value::Null),
            "playerState": status.get("playerState").cloned().unwrap_or(Value::Null),
            "positionMs": status.get("positionMs").cloned().unwrap_or_else(|| json!(0)),
            "durationMs": status.get("durationMs").cloned().unwrap_or_else(|| json!(0)),
            "sampledAtMs": status.get("sampledAtMs").cloned().unwrap_or_else(|| json!(0)),
        })
    }

    fn queue(&self, offset: usize, limit: usize, around_current: bool) -> Value {
        let snapshot = self.snapshot();
        let snapshot = if snapshot.is_null() { fallback_status() } else { snapshot };
        let status = normalized_status(&snapshot);
        let empty = Vec::new();
        let all = snapshot.pointer("/queue/items").and_then(Value::as_array).unwrap_or(&empty);
        let length = integer_number(snapshot.pointer("/queue/length").unwrap_or(&Value::Null), all.len() as f64).max(0.0) as usize;
        let mut offset = if around_current {
            let current = integer_number(snapshot.pointer("/queue/currentIndex").unwrap_or(&Value::Null), -1.0) as isize;
            if current >= 0 { (current as usize).saturating_sub(limit / 2) } else { 0 }
        } else {
            offset
        };
        if length == 0 {
            offset = 0;
        } else if around_current {
            offset = offset.min(length.saturating_sub(limit));
        } else {
            offset = offset.min(length);
        }
        let items = all.iter().skip(offset).take(limit).cloned().collect::<Vec<_>>();
        let returned = items.len();
        let next_offset = if offset + items.len() < length { Some(offset + items.len()) } else { None };
        let summary = stage_queue_summary(&snapshot);
        json!({
            "domain": "player-playback",
            "direction": "inside-out",
            "playbackContext": status.get("playbackContext").cloned().unwrap_or(Value::Null),
            "queueCapabilities": status.get("queueCapabilities").cloned().unwrap_or(Value::Null),
            "queue": {
                "currentIndex": summary.get("currentIndex").cloned().unwrap_or_else(|| json!(-1)),
                "length": summary.get("length").cloned().unwrap_or_else(|| json!(0)),
                "revision": summary.get("revision").cloned().unwrap_or(Value::Null),
                "items": items,
                "offset": offset,
                "limit": limit,
                "returned": returned,
                "hasMore": next_offset.is_some(),
                "nextOffset": next_offset,
            },
        })
    }

    fn control<'a>(&'a self, payload: &'a Value) -> folia_stage::BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async move {
            let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
            let Some(capability_key) = control_capability_key(action) else {
                return Err(invalid("INVALID_STAGE_PLAYER_CONTROL_ACTION", "Unsupported Stage player control action."));
            };
            let status = self.status();
            if !capability(&status, "controlCapabilities", capability_key) {
                return Err(unsupported_control(action, &status["playbackContext"]));
            }
            let position_ms = if action == "seek" {
                let position = payload.get("positionMs").and_then(Value::as_f64).unwrap_or(-1.0).floor();
                if position < 0.0 {
                    return Err(invalid("INVALID_STAGE_PLAYER_SEEK_POSITION", "Stage player seek requires a non-negative positionMs."));
                }
                Some(position as u64)
            } else {
                None
            };
            let (reply, rx) = tokio::sync::oneshot::channel();
            self.commands
                .send(StagePlayerCommand::Control { action: action.to_owned(), position_ms, reply })
                .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "STAGE_PLAYER_CONTROL_UNAVAILABLE", "No Stage player backend is connected."))?;
            wait_reply(rx, "STAGE_PLAYER_REQUEST_REJECTED").await
        })
    }

    fn queue_operation<'a>(&'a self, payload: &'a Value) -> folia_stage::BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async move {
            let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
            let Some(capability_key) = queue_capability_key(action) else {
                return Err(invalid("INVALID_STAGE_PLAYER_QUEUE_ACTION", "Unsupported Stage player queue action."));
            };
            let status = self.status();
            if !capability(&status, "queueCapabilities", capability_key) {
                return Err(unsupported_queue(action, &status["playbackContext"]));
            }
            let (reply, rx) = tokio::sync::oneshot::channel();
            self.commands
                .send(StagePlayerCommand::Queue { payload: payload.clone(), reply })
                .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "STAGE_PLAYER_QUEUE_UNAVAILABLE", "No Stage player backend is connected."))?;
            wait_reply(rx, "STAGE_PLAYER_REQUEST_REJECTED").await
        })
    }

    fn search<'a>(&'a self, payload: &'a Value) -> folia_stage::BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async move {
            let query = payload.get("query").and_then(Value::as_str).unwrap_or("").trim();
            if query.is_empty() {
                return Err(invalid("INVALID_STAGE_PLAYER_SEARCH_QUERY", "Stage player search query is required."));
            }
            if payload.get("provider").is_some_and(|provider| !provider.is_null())
                && payload.get("provider").and_then(Value::as_str).is_none_or(|provider| !valid_provider_id(provider))
            {
                return Err(invalid("INVALID_STAGE_PLAYER_SEARCH_PROVIDER", "Stage player search provider must be an omni provider id."));
            }
            let (reply, rx) = tokio::sync::oneshot::channel();
            self.commands
                .send(StagePlayerCommand::Search { payload: payload.clone(), reply })
                .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "STAGE_PLAYER_SEARCH_UNAVAILABLE", "No Stage player backend is connected."))?;
            wait_reply(rx, "STAGE_SEARCH_REJECTED").await
        })
    }

    fn play<'a>(&'a self, payload: &'a Value) -> folia_stage::BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async move {
            if parse_stage_song_ref(payload.get("songId")).is_none() {
                return Err(invalid(
                    "INVALID_STAGE_PLAYER_PLAY_SONG_ID",
                    "Stage player play payload requires a positive integer songId or a \"<provider>:<songId>\" reference.",
                ));
            }
            let (reply, rx) = tokio::sync::oneshot::channel();
            self.commands
                .send(StagePlayerCommand::Play { payload: payload.clone(), reply })
                .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "STAGE_PLAY_UNAVAILABLE", "No Stage player backend is connected."))?;
            wait_reply(rx, "STAGE_PLAY_REJECTED").await
        })
    }
}

fn valid_provider_id(provider: &str) -> bool {
    let mut chars = provider.chars();
    let Some(first) = chars.next() else { return false };
    first.is_ascii_alphabetic()
        && provider.len() <= 64
        && provider.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

/// Upstream `parseStageSongRef`: numeric ids belong to the default provider; `<provider>:<id>`
/// carries an explicit omni provider. The renderer-facing execution slice consumes the same pair.
pub fn parse_stage_song_ref(value: Option<&Value>) -> Option<(String, String)> {
    let value = value?;
    if let Some(text) = value.as_str()
        && text.contains(':')
    {
        let text = text.trim();
        let separator = text.find(':')?;
        let provider = &text[..separator];
        let id = text[separator + 1..].trim();
        if !valid_provider_id(provider) || id.is_empty() || id.len() > 256 {
            return None;
        }
        if provider != "netease" {
            return Some((provider.to_owned(), id.to_owned()));
        }
        return id.parse::<u64>().ok().filter(|id| *id > 0).map(|id| ("netease".to_owned(), id.to_string()));
    }
    let number = value.as_f64().or_else(|| value.as_str().and_then(|text| text.parse::<f64>().ok()))?;
    if number.fract() != 0.0 || number <= 0.0 {
        return None;
    }
    Some(("netease".to_owned(), (number as u64).to_string()))
}

/// One provider search hit in the HTTP API's stable shape. Numeric ids remain JSON numbers
/// only for the default provider, exactly as upstream's parseStageSongRef normalizes them.
pub fn stage_search_song_json(track: &folia_core::Track) -> Option<Value> {
    let online = track.online.as_ref()?;
    let provider = online.provider.as_str();
    let raw_id = online.id.trim();
    if raw_id.is_empty() || raw_id.len() > 256 {
        return None;
    }
    let (song_id, song_ref) = if provider == "netease" {
        let id = raw_id.parse::<u64>().ok().filter(|id| *id > 0)?;
        (json!(id), format!("netease:{id}"))
    } else {
        (json!(raw_id), format!("{provider}:{raw_id}"))
    };
    let artists = track
        .online_info
        .as_ref()
        .map(|info| info.artists.iter().map(|artist| json!(artist.name)).collect::<Vec<_>>())
        .filter(|artists| !artists.is_empty())
        .or_else(|| track.artist.as_ref().map(|artist| vec![json!(artist)]))
        .unwrap_or_default();
    let duration_ms = track.duration * 1000.0;
    Some(json!({
        "songId": song_id,
        "title": if track.title.trim().is_empty() { "Unknown Song" } else { track.title.trim() },
        "artists": artists,
        "album": track.album.clone().unwrap_or_default(),
        "durationMs": if duration_ms.is_finite() && duration_ms > 0.0 { json!(duration_ms.floor() as i64) } else { Value::Null },
        "coverUrl": track.cover_url.clone(),
        "provider": provider,
        "songRef": song_ref,
    }))
}

/// Main-process normalization of `songIds`-wins-over-`songId`; invalid entries are dropped.
pub fn stage_payload_song_refs(payload: &Value) -> Vec<(String, String)> {
    let listed = payload
        .get("songIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(|id| parse_stage_song_ref(Some(id))).collect::<Vec<_>>())
        .unwrap_or_default();
    if !listed.is_empty() {
        return listed;
    }
    parse_stage_song_ref(payload.get("songId")).into_iter().collect()
}

fn fallback_status() -> Value {
    json!({
        "playbackContext": "normal-playback",
        "current": null,
        "playerState": "IDLE",
        "positionMs": 0,
        "durationMs": 0,
        "sampledAtMs": 0,
        "updatedAt": 0,
        "controlCapabilities": {"play": false, "pause": false, "resume": false, "seek": false, "previous": false, "next": false},
        "queueCapabilities": {"append": false, "insertNext": false, "remove": false, "move": false, "select": false, "clear": false},
        "queue": {"items": [], "currentIndex": -1, "length": 0},
    })
}

/// Re-shape the typed local/online track as the upstream SongResult rows the fixture-verified
/// Stage snapshot builder consumes. This is deliberately a playback DTO, not the mod host's
/// opaque pool reference shape.
pub fn playback_song_json(track: &folia_core::Track) -> Value {
    let artists = track
        .online_info
        .as_ref()
        .map(|info| info.artists.iter().map(|artist| json!({"id":artist.id,"name":artist.name})).collect::<Vec<_>>())
        .filter(|artists| !artists.is_empty())
        .or_else(|| track.artist.as_ref().map(|artist| vec![json!({"id":0,"name":artist})]))
        .unwrap_or_default();
    let mut song = json!({
        "id": track.online.as_ref().map(|online| online.id.clone()).unwrap_or_else(|| track.id.to_string()),
        "name": track.title,
        "providerId": track.online.as_ref().map(|online| online.provider.clone()).unwrap_or_default(),
        "artists": artists,
        "album": {
            "id": track.online_info.as_ref().map(|info| info.album_id.clone()).unwrap_or_else(|| "0".to_owned()),
            "name": track.album.clone().unwrap_or_default(),
            "coverUrl": track.cover_url,
        },
        "durationMs": track.duration * 1000.0,
        "aliases": [],
        "translatedNames": [],
    });
    if let Some(online) = track.online.as_ref() {
        song["sourceType"] = json!("cloud");
        song["sourceRef"] = json!({"kind":"online","providerId":online.provider,"mediaId":online.id});
    } else {
        song["isLocal"] = json!(true);
        song["localRef"] = json!({"songId":track.id});
        song["sourceRef"] = json!({"kind":"local","mediaId":track.id});
    }
    song
}
