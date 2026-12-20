// Now Playing and PlayerCap websocket clients with upstream-shaped normalisation and supervised reconnects.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::{NowPlayingLyricPayload, NowPlayingTrackSnapshot, PlayerCapEvent};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SourceConnectionStatus {
    #[default]
    Idle,
    Probing,
    Connecting,
    Connected,
    Disconnected,
    Unreachable,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NowPlayingEvent {
    ConnectionStatus(SourceConnectionStatus),
    Track(Option<NowPlayingTrackSnapshot>),
    Lyric(Option<NowPlayingLyricPayload>),
    PauseState(bool),
    Progress { progress_ms: u64, is_replay: bool, precise: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerCapClientEvent {
    ConnectionStatus(SourceConnectionStatus),
    ServiceStatus(Value),
    Frame(PlayerCapEvent),
    Disconnect,
}

#[derive(Clone)]
struct ClientShutdown {
    stopped: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl ClientShutdown {
    fn new() -> Self {
        Self { stopped: Arc::new(AtomicBool::new(false)), notify: Arc::new(Notify::new()) }
    }
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    async fn notified(&self) {
        self.notify.notified().await;
    }
}

pub struct SourceClientHandle {
    shutdown: ClientShutdown,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for SourceClientHandle {
    fn drop(&mut self) {
        self.shutdown.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn spawn_client(
    name: &'static str,
    run: impl FnOnce(ClientShutdown) -> BoxFutureVoid + Send + 'static,
) -> (SourceClientHandle, ClientShutdown) {
    let shutdown = ClientShutdown::new();
    let shutdown_task = shutdown.clone();
    let thread = thread::Builder::new().name(name.to_owned()).spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(_) => return,
        };
        runtime.block_on(run(shutdown_task).0);
    });
    let thread = thread.ok();
    (SourceClientHandle { shutdown: shutdown.clone(), thread }, shutdown)
}

type BoxFutureVoid = PinBoxFuture;
struct PinBoxFuture(std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>);

pub fn start_now_playing_client(
    ws_url: impl Into<String>,
    reconnect_delay: Duration,
) -> (SourceClientHandle, mpsc::Receiver<NowPlayingEvent>) {
    let (sender, receiver) = mpsc::sync_channel(256);
    let ws_url = ws_url.into();
    let (handle, _) = spawn_client("folia-now-playing", move |shutdown| {
        PinBoxFuture(Box::pin(now_playing_loop(ws_url, reconnect_delay, sender, shutdown)))
    });
    (handle, receiver)
}

async fn now_playing_loop(
    ws_url: String,
    reconnect_delay: Duration,
    sender: mpsc::SyncSender<NowPlayingEvent>,
    shutdown: ClientShutdown,
) {
    loop {
        if shutdown.stopped() {
            break;
        }
        let _ = sender.send(NowPlayingEvent::ConnectionStatus(SourceConnectionStatus::Connecting));
        let connected = tokio::select! {
            _ = shutdown.notified() => break,
            result = tokio::time::timeout(Duration::from_secs(3), tokio_tungstenite::connect_async(&ws_url)) => result,
        };
        let Ok(Ok((socket, _))) = connected else {
            let _ = sender.send(NowPlayingEvent::ConnectionStatus(SourceConnectionStatus::Error));
            if !wait_reconnect(&shutdown, reconnect_delay).await {
                break;
            }
            continue;
        };
        let _ = sender.send(NowPlayingEvent::ConnectionStatus(SourceConnectionStatus::Connected));
        let mut last_precise = None::<(u64, std::time::Instant)>;
        let mut duration_ms = 0_u64;
        let mut last_track = None::<NowPlayingTrackSnapshot>;
        let mut last_lyric = None::<NowPlayingLyricPayload>;
        let (_, mut read) = socket.split();
        loop {
            let message = tokio::select! {
                _ = shutdown.notified() => return,
                message = read.next() => message,
            };
            let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) = message else { break };
            let Ok(payload) = serde_json::from_str::<Value>(&text) else { continue };
            let event = payload.get("event").and_then(Value::as_str).unwrap_or("");
            let data = payload.get("data").cloned().unwrap_or(Value::Null);
            match event {
                "Track" => {
                    let track = normalize_now_playing_track(&data);
                    if track != last_track {
                        duration_ms = track.as_ref().and_then(|track| track.duration_ms).unwrap_or(duration_ms);
                        last_track = track.clone();
                        // Upstream deliberately does not publish a null track here; only stop(reset)
                        // clears it, because now-playing has no explicit track-clear event.
                        if let Some(track) = track {
                            let _ = sender.send(NowPlayingEvent::Track(Some(track)));
                        }
                    }
                }
                "Lyric" => {
                    let lyric = normalize_now_playing_lyric(&data);
                    if lyric != last_lyric {
                        if let Some(duration) = lyric.as_ref().and_then(|lyric| lyric.duration_ms) {
                            duration_ms = duration;
                        }
                        last_lyric = lyric.clone();
                        let _ = sender.send(NowPlayingEvent::Lyric(lyric));
                    }
                }
                "PlayerPauseState" => {
                    let paused = data.get("isPaused").and_then(Value::as_bool).unwrap_or(false);
                    let coarse = normalize_pause_progress(&data, duration_ms);
                    let precise = last_precise.is_some_and(|(_, at)| at.elapsed() <= Duration::from_secs(5));
                    let progress = if precise { last_precise.map(|(value, _)| value).unwrap_or(0) } else { coarse };
                    let _ = sender.send(NowPlayingEvent::PauseState(paused));
                    let _ = sender.send(NowPlayingEvent::Progress { progress_ms: progress, is_replay: false, precise });
                }
                "PlayerProgress" => {
                    let progress = data.get("progress").and_then(Value::as_u64).unwrap_or(0);
                    last_precise = Some((progress, std::time::Instant::now()));
                    let _ = sender.send(NowPlayingEvent::Progress {
                        progress_ms: progress,
                        is_replay: false,
                        precise: true,
                    });
                }
                "PlayerProgressReplay" => {
                    last_precise = Some((0, std::time::Instant::now()));
                    let _ = sender.send(NowPlayingEvent::Progress { progress_ms: 0, is_replay: true, precise: true });
                }
                _ => {}
            }
        }
        let _ = sender.send(NowPlayingEvent::ConnectionStatus(SourceConnectionStatus::Error));
        if !wait_reconnect(&shutdown, reconnect_delay).await {
            break;
        }
    }
}

pub fn normalize_now_playing_track(raw: &Value) -> Option<NowPlayingTrackSnapshot> {
    let object = raw.as_object()?;
    let title = object.get("title").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let artist = object.get("author").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let album = object.get("album").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let cover = object.get("cover").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let duration_ms = normalize_duration_ms(object.get("duration"));
    let id = object.get("id").and_then(js_string_value);
    if title.is_empty() && artist.is_empty() && album.is_empty() && cover.is_empty() && duration_ms == 0 && id.is_none() {
        return None;
    }
    Some(NowPlayingTrackSnapshot {
        id,
        title: if title.is_empty() { "Now Playing".to_owned() } else { title },
        artist: if artist.is_empty() { "Now Playing".to_owned() } else { artist },
        album,
        cover_url: (!cover.is_empty()).then_some(cover),
        duration_ms: (duration_ms != 0).then_some(duration_ms),
        is_video: None,
        is_advertisement: None,
    })
}

pub fn normalize_now_playing_lyric(raw: &Value) -> Option<NowPlayingLyricPayload> {
    let object = raw.as_object()?;
    let lrc = object.get("lrc").and_then(Value::as_str).unwrap_or("").to_owned();
    let translated = object.get("translatedLyric").and_then(Value::as_str).unwrap_or("").to_owned();
    let karaoke = object.get("karaokeLyric").and_then(Value::as_str).map(extract_qrc_lyric).unwrap_or_default();
    let has_usable = !lrc.trim().is_empty() || !translated.trim().is_empty() || !karaoke.trim().is_empty();
    let declared_lyric = object.get("hasLyric").and_then(Value::as_bool).unwrap_or(false);
    let declared_karaoke = object.get("hasKaraokeLyric").and_then(Value::as_bool).unwrap_or(false);
    if !has_usable && !declared_lyric && !declared_karaoke {
        return None;
    }
    let duration_ms = normalize_duration_ms(object.get("duration"));
    Some(NowPlayingLyricPayload {
        source: object.get("source").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()).map(|value| value.to_ascii_lowercase()),
        title: object.get("title").and_then(Value::as_str).unwrap_or("").trim().to_owned(),
        artist: object.get("author").and_then(Value::as_str).unwrap_or("").trim().to_owned(),
        duration_ms: (duration_ms != 0).then_some(duration_ms),
        has_lyric: declared_lyric || !lrc.trim().is_empty(),
        has_translated_lyric: object.get("hasTranslatedLyric").and_then(Value::as_bool).unwrap_or(false) || !translated.trim().is_empty(),
        has_karaoke_lyric: declared_karaoke || !karaoke.trim().is_empty(),
        lrc: (!lrc.is_empty()).then_some(lrc),
        translated_lyric: (!translated.is_empty()).then_some(translated),
        karaoke_lyric: (!karaoke.is_empty()).then_some(karaoke),
    })
}

fn js_string_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Array(_) | Value::Object(_) => Some(value.to_string()),
    }
}

fn js_number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    let numeric = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        Value::Null => 0.0,
        Value::Bool(flag) => u8::from(*flag) as f64,
        Value::Array(_) | Value::Object(_) => return None,
    };
    numeric.is_finite().then_some(numeric)
}

fn normalize_duration_ms(value: Option<&Value>) -> u64 {
    let Some(numeric) = js_number(value) else { return 0 };
    let safe = numeric.max(0.0);
    if safe > 0.0 && safe < 10_000.0 {
        return (safe * 1000.0).floor() as u64;
    }
    safe.floor() as u64
}

fn normalize_pause_progress(data: &Value, duration_ms: u64) -> u64 {
    let raw = js_number(data.get("seekbarCurrentPosition"));
    let percent = js_number(data.get("statePercent"));
    if raw.is_none() {
        if let Some(percent) = percent {
            if duration_ms > 0 {
                return (((duration_ms as f64 * percent).floor()).min(duration_ms as f64).max(0.0)) as u64;
            }
        }
        return 0;
    }
    let safe = raw.unwrap_or(0.0).max(0.0);
    if duration_ms > 0 {
        let duration_sec = duration_ms as f64 / 1000.0;
        if safe <= duration_sec + 1.0 {
            return ((safe * 1000.0).floor() as u64).min(duration_ms);
        }
    }
    safe.floor() as u64
}

fn extract_qrc_lyric(value: &str) -> String {
    let trimmed = value.trim();
    if !trimmed.starts_with("<?xml") && !trimmed.contains("<Lyric_") {
        return value.to_owned();
    }
    let pattern = regex::Regex::new(r#"(?i)LyricContent="([\s\S]*?)"\s*/?>"#).unwrap();
    let Some(captures) = pattern.captures(trimmed) else { return value.to_owned() };
    decode_xml_entities(captures.get(1).map(|capture| capture.as_str()).unwrap_or("")).replace("\r\n", "\n")
}

fn decode_xml_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&#10;", "\n")
        .replace("&#x0A;", "\n")
        .replace("&#x0a;", "\n")
        .replace("&#13;", "\r")
        .replace("&#x0D;", "\r")
        .replace("&#x0d;", "\r")
}

async fn wait_reconnect(shutdown: &ClientShutdown, delay: Duration) -> bool {
    if shutdown.stopped() {
        return false;
    }
    tokio::select! {
        _ = shutdown.notified() => false,
        _ = tokio::time::sleep(delay) => true,
    }
}

pub fn start_playercap_client(
    host: impl Into<String>,
    player: Option<String>,
    reconnect_delay: Duration,
) -> (SourceClientHandle, mpsc::Receiver<PlayerCapClientEvent>) {
    let (sender, receiver) = mpsc::sync_channel(256);
    let host = host.into();
    let host = if host.is_empty() { "localhost:8765".to_owned() } else { host };
    let (handle, _) = spawn_client("folia-playercap", move |shutdown| {
        PinBoxFuture(Box::pin(playercap_loop(host, player, reconnect_delay, sender, shutdown)))
    });
    (handle, receiver)
}

async fn playercap_loop(
    host: String,
    player: Option<String>,
    reconnect_delay: Duration,
    sender: mpsc::SyncSender<PlayerCapClientEvent>,
    shutdown: ClientShutdown,
) {
    loop {
        if shutdown.stopped() {
            break;
        }
        let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Probing));
        let status = tokio::select! {
            _ = shutdown.notified() => break,
            result = tokio::time::timeout(Duration::from_secs(2), fetch_service_status(&host)) => result,
        };
        let Ok(Some(status)) = status else {
            let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Unreachable));
            if !wait_reconnect(&shutdown, reconnect_delay).await {
                break;
            }
            continue;
        };
        let _ = sender.send(PlayerCapClientEvent::ServiceStatus(status));
        let ws_url = match player.as_deref().filter(|player| !player.is_empty()) {
            Some(player) => format!("ws://{host}/{player}/ws"),
            None => format!("ws://{host}/ws"),
        };
        let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Connecting));
        let connected = tokio::select! {
            _ = shutdown.notified() => break,
            result = tokio::time::timeout(Duration::from_secs(3), tokio_tungstenite::connect_async(ws_url)) => result,
        };
        let Ok(Ok((socket, _))) = connected else {
            let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Unreachable));
            if !wait_reconnect(&shutdown, reconnect_delay).await {
                break;
            }
            continue;
        };
        let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Connected));
        let (_, mut read) = socket.split();
        loop {
            let message = tokio::select! {
                _ = shutdown.notified() => return,
                message = read.next() => message,
            };
            let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) = message else { break };
            let Ok(event) = serde_json::from_str::<PlayerCapEvent>(&text) else { continue };
            if event.kind.is_empty() {
                continue;
            }
            let _ = sender.send(PlayerCapClientEvent::Frame(event));
        }
        let _ = sender.send(PlayerCapClientEvent::Disconnect);
        let _ = sender.send(PlayerCapClientEvent::ConnectionStatus(SourceConnectionStatus::Disconnected));
        if !wait_reconnect(&shutdown, reconnect_delay).await {
            break;
        }
    }
}

async fn fetch_service_status(host: &str) -> Option<Value> {
    let stream = tokio::net::TcpStream::connect(host).await.ok()?;
    let (mut read_half, mut write_half) = stream.into_split();
    write_half
        .write_all(format!("GET /service-status HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .ok()?;
    let mut response = Vec::new();
    read_half.read_to_end(&mut response).await.ok()?;
    let header_end = response.windows(4).position(|window| window == b"\r\n\r\n")?;
    let body = &response[header_end + 4..];
    let json: Value = serde_json::from_slice(body).ok()?;
    json.get("data").cloned()
}


#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn now_playing_duration_is_seconds_until_player_progress_scale() {
        let track =
            normalize_now_playing_track(&serde_json::json!({"title":"Song","author":"Artist","duration":170})).unwrap();
        assert_eq!(track.duration_ms, Some(170_000));
    }

    #[test]
    fn playercap_frames_parse_with_type_player_and_data() {
        let event: PlayerCapEvent = serde_json::from_value(serde_json::json!({
            "type":"lyric_update","player":"netease","data":{"index":2,"text":"line","subText":"","timestamp":1.0,"playTime":5.0,"position":4.0,"progress":0.5}
        })).unwrap();
        assert_eq!(event.kind, "lyric_update");
        assert_eq!(event.player, "netease");
    }
}
