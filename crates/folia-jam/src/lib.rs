//! Internet listen-together protocol and relay client.
//!
//! The relay carries small JSON control frames only. Media is not proxied by this protocol;
//! room members resolve provider-streamed tracks from their own music-provider access.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

pub const CODE_ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 6;
pub const MAX_MEMBERS: usize = 16;
pub const MAX_FRAME_BYTES: usize = 256 * 1024;
pub const MAX_QUEUE_ITEMS: usize = 128;
pub const PROTOCOL_VERSION: &str = "1";

/// Milliseconds since the Unix epoch. Relay-mediated sessions use the relay's Unix-clock
/// timestamps as their common time domain.
pub fn unix_ms() -> i64 {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()).unwrap_or(i64::MAX)
}

/// A fresh room code without visually ambiguous characters.
pub fn new_code() -> String {
    random_token(CODE_LEN)
}

/// Random uppercase room/member token drawn from the OS-backed secure RNG. A generator
/// failure yields an empty string rather than a predictable time-seeded fallback.
pub fn random_token(len: usize) -> String {
    let alphabet = CODE_ALPHABET.as_bytes();
    let mut bytes = vec![0_u8; len];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        return String::new();
    }
    bytes.iter().map(|byte| alphabet[usize::from(*byte) % alphabet.len()] as char).collect()
}

/// A 128-bit invite/session secret drawn from the OS RNG (32 lowercase hex characters).
/// Used as the member/session credential where the relay protocol accepts one; room codes
/// remain six characters for relay protocol compatibility.
pub fn random_session_token() -> Option<String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new().fill(&mut bytes).ok()?;
    let mut out = String::with_capacity(32);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Some(out)
}

/// Normalizes spaces, dashes and case out of a room code.
pub fn normalize_code(code: &str) -> Option<String> {
    let normalized: String =
        code.chars().filter(|ch| !ch.is_whitespace() && *ch != '-').collect::<String>().to_ascii_uppercase();
    (normalized.len() == CODE_LEN && normalized.chars().all(|ch| CODE_ALPHABET.contains(ch))).then_some(normalized)
}

/// Validates and normalizes a user-entered relay base URL.
pub fn normalize_relay_url(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('/');
    if input.is_empty() || input.len() > 512 || input.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return None;
    }
    let url = url::Url::parse(input).ok()?;
    if !matches!(url.scheme(), "ws" | "wss")
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    // Plain ws:// is cleartext: allow it only for a loopback development relay.
    // Internet relays must be wss:// so the relay connection gets TLS
    // certificate validation through the platform trust store.
    if url.scheme() == "ws" {
        let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']');
        let loopback = host.eq_ignore_ascii_case("localhost")
            || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if !loopback {
            return None;
        }
    }
    Some(input.to_owned())
}

/// WebSocket address for one room connection.
pub fn socket_url(relay: &str, code: &str, create: bool, name: &str) -> Option<String> {
    let base = normalize_relay_url(relay)?;
    let code = normalize_code(code)?;
    let mut url = url::Url::parse(&format!("{base}/jam/{code}")).ok()?;
    url.query_pairs_mut()
        .append_pair("create", if create { "1" } else { "0" })
        .append_pair("name", name)
        .append_pair("v", PROTOCOL_VERSION);
    Some(url.into())
}

/// Human-copyable invite link for the same room. It intentionally does not imply deep-link
/// support; the page explains which server and room code to enter in Folia.
pub fn invite_link(relay: &str, code: &str) -> Option<String> {
    let base = normalize_relay_url(relay)?;
    let code = normalize_code(code)?;
    let http = base.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1);
    Some(format!("{http}/jam/{code}"))
}

#[derive(Debug, Clone, Copy, Default)]
struct ClockSample {
    offset: i64,
    rtt: i64,
}

/// Host/server-clock minus local-clock estimate, in milliseconds. This is the estimator used by
/// Folia's LAN listen-together sync: keep recent round trips and take the median of the fastest half.
#[derive(Debug, Default)]
pub struct ClockEstimator {
    samples: VecDeque<ClockSample>,
}

impl ClockEstimator {
    pub const MAX_SAMPLES: usize = 9;

    pub fn add(&mut self, t1: i64, t2: i64, t3: i64, t4: i64) {
        let rtt = (t4 - t1) - (t3 - t2);
        if t4 < t1 || t3 < t2 || rtt < 0 {
            return;
        }
        let offset = ((t2 - t1) + (t3 - t4)) / 2;
        self.samples.push_back(ClockSample { offset, rtt });
        while self.samples.len() > Self::MAX_SAMPLES {
            self.samples.pop_front();
        }
    }

    pub fn ready(&self) -> bool {
        !self.samples.is_empty()
    }

    pub fn offset_ms(&self) -> i64 {
        self.fastest_half_median(true)
    }

    pub fn rtt_ms(&self) -> i64 {
        self.fastest_half_median(false)
    }

    pub fn samples(&self) -> usize {
        self.samples.len()
    }

    fn fastest_half_median(&self, offset: bool) -> i64 {
        if self.samples.is_empty() {
            return 0;
        }
        let mut samples: Vec<_> = self.samples.iter().copied().collect();
        samples.sort_unstable_by_key(|sample| sample.rtt);
        samples.truncate(samples.len().div_ceil(2));
        let mut values: Vec<_> =
            samples.into_iter().map(|sample| if offset { sample.offset } else { sample.rtt }).collect();
        values.sort_unstable();
        let middle = values.len() / 2;
        if values.len() % 2 == 1 { values[middle] } else { (values[middle - 1] + values[middle]) / 2 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JamArtistRef {
    pub id: String,
    pub name: String,
}

/// Provider resolver metadata. It contains platform identifiers only, never credentials.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JamOnlineInfo {
    pub album_id: String,
    pub artists: Vec<JamArtistRef>,
    pub audio_id: String,
    /// Provider quality key → provider hash/key, with Folia's lowercase quality names as keys.
    pub quality_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum JamTrackSource {
    /// Metadata is shared so the room can display the queue, but no file path or audio is shared.
    Local,
    Online {
        provider: String,
        id: String,
        #[serde(default)]
        info: JamOnlineInfo,
        #[serde(default)]
        cover_url: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JamTrack {
    /// Stable queue identity chosen by the sender.
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u64,
    pub source: JamTrackSource,
}

impl JamTrack {
    pub fn online(&self) -> bool {
        matches!(self.source, JamTrackSource::Online { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JamState {
    pub queue: Vec<JamTrack>,
    pub index: usize,
    pub current_key: String,
    pub position_ms: u64,
    /// Relay-clock time at which `position_ms` was sampled.
    pub at_server_ms: i64,
    pub playing: bool,
    pub speed: f32,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JamTick {
    pub current_key: String,
    pub position_ms: u64,
    pub at_server_ms: i64,
    pub playing: bool,
    pub speed: f32,
    pub revision: u64,
}

impl JamTick {
    pub fn position_at(&self, server_now_ms: i64) -> u64 {
        let elapsed = if self.playing {
            let raw = server_now_ms.saturating_sub(self.at_server_ms).max(0) as f64;
            (raw * f64::from(self.speed.max(0.0))).round() as u64
        } else {
            0
        };
        self.position_ms.saturating_add(elapsed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum JamCommand {
    Toggle,
    Next,
    Previous,
    Seek { position_ms: u64 },
    Jump { index: usize },
    Add { track: JamTrack },
    PlayNext { track: JamTrack },
}

impl JamCommand {
    pub fn is_playback_control(&self) -> bool {
        matches!(self, Self::Toggle | Self::Next | Self::Previous | Self::Seek { .. } | Self::Jump { .. })
    }

    pub fn valid(&self) -> bool {
        match self {
            Self::Add { track } | Self::PlayNext { track } => track.online() && validate_track(track),
            Self::Seek { position_ms } => *position_ms <= 24 * 60 * 60 * 1000,
            Self::Jump { index } => *index < MAX_QUEUE_ITEMS,
            Self::Toggle | Self::Next | Self::Previous => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JamMember {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stamped<T> {
    pub value: T,
    /// Relay receive time; useful for freshness/ordering. Playback timing uses the state's own
    /// `at_server_ms`, stamped by the host after relay-clock synchronization.
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientFrame {
    Ping { c: i64 },
    State { state: JamState },
    Tick { tick: JamTick },
    Control { control: bool, queue: bool },
    Req { cmd: JamCommand },
    End,
    Bye,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerFrame {
    Welcome {
        you: String,
        host: String,
        control: bool,
        queue: bool,
        members: Vec<JamMember>,
        now: i64,
        state: Option<Stamped<JamState>>,
        tick: Option<Stamped<JamTick>>,
    },
    Members {
        host: String,
        members: Vec<JamMember>,
    },
    Control {
        control: bool,
        queue: bool,
    },
    State {
        state: JamState,
        ts: i64,
    },
    Tick {
        tick: JamTick,
        ts: i64,
    },
    Req {
        from: String,
        name: String,
        cmd: JamCommand,
    },
    Pong {
        c: i64,
        t2: i64,
        t3: i64,
    },
    Error {
        code: String,
        msg: Option<String>,
    },
    Ended,
}

fn bounded(text: &str, max: usize) -> bool {
    !text.chars().any(char::is_control) && text.chars().count() <= max
}

pub fn validate_track(track: &JamTrack) -> bool {
    if !bounded(&track.key, 256)
        || !bounded(&track.title, 512)
        || !bounded(&track.artist, 512)
        || !bounded(&track.album, 512)
        || track.duration_ms > 24 * 60 * 60 * 1000
    {
        return false;
    }
    match &track.source {
        JamTrackSource::Local => true,
        JamTrackSource::Online { provider, id, info, cover_url } => {
            let hashes_valid =
                info.quality_hashes.iter().all(|(quality, hash)| bounded(quality, 24) && bounded(hash, 512));
            let artists_valid =
                info.artists.iter().all(|artist| bounded(&artist.id, 256) && bounded(&artist.name, 512));
            let cover_valid = cover_url.as_ref().is_none_or(|url| {
                url.len() <= 2048
                    && (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(char::is_control)
            });
            bounded(provider, 64)
                && bounded(id, 512)
                && bounded(&info.album_id, 512)
                && bounded(&info.audio_id, 512)
                && hashes_valid
                && artists_valid
                && cover_valid
        }
    }
}

pub fn validate_state(state: &JamState) -> bool {
    state.queue.len() <= MAX_QUEUE_ITEMS
        && state.index < state.queue.len().max(1)
        && state.queue.iter().all(validate_track)
        && bounded(&state.current_key, 256)
        && state.speed.is_finite()
        && state.speed > 0.0
        && state.speed <= 4.0
        && state.position_ms <= 24 * 60 * 60 * 1000
}

pub fn validate_tick(tick: &JamTick) -> bool {
    bounded(&tick.current_key, 256)
        && tick.speed.is_finite()
        && tick.speed > 0.0
        && tick.speed <= 4.0
        && tick.position_ms <= 24 * 60 * 60 * 1000
}

#[derive(Debug)]
pub enum JamEvent {
    Welcome {
        you: String,
        host: String,
        control: bool,
        queue: bool,
        members: Vec<JamMember>,
        state: Option<Stamped<JamState>>,
        tick: Option<Stamped<JamTick>>,
    },
    Members {
        host: String,
        members: Vec<JamMember>,
    },
    Control {
        control: bool,
        queue: bool,
    },
    State(Stamped<JamState>),
    Tick(Stamped<JamTick>),
    Request {
        from: String,
        name: String,
        cmd: JamCommand,
    },
    Clock {
        offset_ms: i64,
        rtt_ms: i64,
        samples: usize,
    },
    Notice {
        code: String,
        message: String,
    },
    Reconnecting,
    Closed(String),
}

enum ClientCommand {
    Frame(ClientFrame),
    Leave,
}

/// One relay room connection. The socket and reconnect loop live on a small dedicated runtime;
/// the UI sends frames and polls events without blocking.
pub struct JamClient {
    pub code: String,
    outgoing: mpsc::UnboundedSender<ClientCommand>,
    events: std_mpsc::Receiver<JamEvent>,
    offset_ms: Arc<AtomicI64>,
    rtt_ms: Arc<AtomicI64>,
}

impl JamClient {
    pub fn start(relay: String, code: String, create: bool, name: String) -> Result<Self, String> {
        let relay =
            normalize_relay_url(&relay).ok_or_else(|| "relay URL must start with ws:// or wss://".to_owned())?;
        let code =
            normalize_code(&code).ok_or_else(|| "room code must be six unambiguous letters or digits".to_owned())?;
        let (outgoing, receiver) = mpsc::unbounded_channel();
        let (events, event_receiver) = std_mpsc::channel();
        let offset_ms = Arc::new(AtomicI64::new(0));
        let rtt_ms = Arc::new(AtomicI64::new(0));
        let conn = Conn {
            relay,
            code: code.clone(),
            create,
            name,
            events,
            offset_ms: Arc::clone(&offset_ms),
            rtt_ms: Arc::clone(&rtt_ms),
        };
        std::thread::Builder::new()
            .name("folia-jam-client".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        tracing::warn!(error = %error, "jam client runtime failed");
                        return;
                    }
                };
                runtime.block_on(conn.run(receiver));
            })
            .map_err(|error| format!("jam client thread failed: {error}"))?;
        Ok(Self { code, outgoing, events: event_receiver, offset_ms, rtt_ms })
    }

    pub fn try_recv(&self) -> Option<JamEvent> {
        self.events.try_recv().ok()
    }

    pub fn send_state(&self, state: JamState) {
        self.send(ClientFrame::State { state });
    }

    pub fn send_tick(&self, tick: JamTick) {
        self.send(ClientFrame::Tick { tick });
    }

    pub fn set_control(&self, control: bool, queue: bool) {
        self.send(ClientFrame::Control { control, queue });
    }

    pub fn request(&self, cmd: JamCommand) {
        self.send(ClientFrame::Req { cmd });
    }

    pub fn end(&self) {
        self.send(ClientFrame::End);
    }

    pub fn leave(&self) {
        let _ = self.outgoing.send(ClientCommand::Leave);
    }

    /// Relay-clock now according to the newest synchronized offset.
    pub fn server_now_ms(&self) -> i64 {
        unix_ms().saturating_add(self.offset_ms.load(Ordering::Relaxed))
    }

    pub fn clock_offset_ms(&self) -> i64 {
        self.offset_ms.load(Ordering::Relaxed)
    }

    pub fn clock_rtt_ms(&self) -> i64 {
        self.rtt_ms.load(Ordering::Relaxed)
    }

    fn send(&self, frame: ClientFrame) {
        let _ = self.outgoing.send(ClientCommand::Frame(frame));
    }
}

impl Drop for JamClient {
    fn drop(&mut self) {
        self.leave();
    }
}

enum End {
    Done(Option<String>),
    Refused(String),
    Dropped(String),
}

struct Conn {
    relay: String,
    code: String,
    create: bool,
    name: String,
    events: std_mpsc::Sender<JamEvent>,
    offset_ms: Arc<AtomicI64>,
    rtt_ms: Arc<AtomicI64>,
}

impl Conn {
    fn emit(&self, event: JamEvent) {
        let _ = self.events.send(event);
    }

    async fn run(mut self, mut outgoing: mpsc::UnboundedReceiver<ClientCommand>) {
        let mut retries = 0_u32;
        loop {
            let started = Instant::now();
            let end = self.session(&mut outgoing).await;
            if started.elapsed() > Duration::from_secs(120) {
                retries = 0;
            }
            match end {
                End::Done(message) => {
                    if let Some(message) = message {
                        self.emit(JamEvent::Closed(message));
                    }
                    return;
                }
                End::Refused(message) => {
                    self.emit(JamEvent::Closed(message));
                    return;
                }
                End::Dropped(error) => {
                    tracing::warn!(error = %error, "jam connection dropped");
                    self.create = false;
                    retries = retries.saturating_add(1);
                    if retries > 6 {
                        self.emit(JamEvent::Closed("connection to the jam relay was lost".into()));
                        return;
                    }
                    self.emit(JamEvent::Reconnecting);
                    tokio::time::sleep(Duration::from_secs(u64::from(retries) * 2)).await;
                    if outgoing.is_closed() {
                        return;
                    }
                }
            }
        }
    }

    async fn session(&mut self, outgoing: &mut mpsc::UnboundedReceiver<ClientCommand>) -> End {
        let Some(url) = socket_url(&self.relay, &self.code, self.create, &self.name) else {
            return End::Refused("invalid relay URL or room code".into());
        };
        let socket = match tokio::time::timeout(Duration::from_secs(12), tokio_tungstenite::connect_async(url)).await {
            Ok(Ok((socket, _))) => socket,
            Ok(Err(error)) => return End::Dropped(error.to_string()),
            Err(_) => return End::Dropped("connection timed out".into()),
        };
        let (mut write, mut read) = socket.split();
        let mut clock = ClockEstimator::default();
        let mut clock_tick = tokio::time::interval(Duration::from_millis(200));
        let mut burst_left = 5_u32;
        let mut last_ping = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now);
        let mut last_rx = Instant::now();
        loop {
            tokio::select! {
                command = outgoing.recv() => match command {
                    Some(ClientCommand::Frame(frame)) => {
                        let Ok(text) = serde_json::to_string(&frame) else { continue };
                        if let Err(error) = write.send(Message::text(text)).await {
                            return End::Dropped(error.to_string());
                        }
                    }
                    Some(ClientCommand::Leave) | None => {
                        if let Ok(text) = serde_json::to_string(&ClientFrame::Bye) {
                            let _ = write.send(Message::text(text)).await;
                        }
                        let _ = write.close().await;
                        return End::Done(None);
                    }
                },
                _ = clock_tick.tick() => {
                    if last_rx.elapsed() > Duration::from_secs(60) {
                        return End::Dropped("the relay stopped answering".into());
                    }
                    if burst_left > 0 || last_ping.elapsed() >= Duration::from_secs(15) {
                        burst_left = burst_left.saturating_sub(1);
                        last_ping = Instant::now();
                        let frame = ClientFrame::Ping { c: unix_ms() };
                        if let Ok(text) = serde_json::to_string(&frame) {
                            if let Err(error) = write.send(Message::text(text)).await {
                                return End::Dropped(error.to_string());
                            }
                        }
                    }
                }
                incoming = read.next() => {
                    last_rx = Instant::now();
                    let text = match incoming {
                        Some(Ok(Message::Text(text))) => text.to_string(),
                        Some(Ok(Message::Close(_))) | None => return End::Dropped("the relay closed the connection".into()),
                        Some(Ok(_)) => continue,
                        Some(Err(error)) => return End::Dropped(error.to_string()),
                    };
                    let frame = match serde_json::from_str::<ServerFrame>(&text) {
                        Ok(frame) => frame,
                        Err(error) => {
                            tracing::warn!(error = %error, "unreadable jam relay frame");
                            continue;
                        }
                    };
                    match frame {
                        ServerFrame::Welcome { you, host, control, queue, members, now, state, tick } => {
                            let first_offset = now.saturating_sub(unix_ms());
                            self.offset_ms.store(first_offset, Ordering::Relaxed);
                            burst_left = 5;
                            self.create = false;
                            self.emit(JamEvent::Welcome { you, host, control, queue, members, state, tick });
                        }
                        ServerFrame::Members { host, members } => self.emit(JamEvent::Members { host, members }),
                        ServerFrame::Control { control, queue } => self.emit(JamEvent::Control { control, queue }),
                        ServerFrame::State { state, ts } => self.emit(JamEvent::State(Stamped { value: state, ts })),
                        ServerFrame::Tick { tick, ts } => self.emit(JamEvent::Tick(Stamped { value: tick, ts })),
                        ServerFrame::Req { from, name, cmd } => self.emit(JamEvent::Request { from, name, cmd }),
                        ServerFrame::Pong { c, t2, t3 } => {
                            clock.add(c, t2, t3, unix_ms());
                            if clock.ready() {
                                let offset = clock.offset_ms();
                                let rtt = clock.rtt_ms();
                                self.offset_ms.store(offset, Ordering::Relaxed);
                                self.rtt_ms.store(rtt, Ordering::Relaxed);
                                self.emit(JamEvent::Clock { offset_ms: offset, rtt_ms: rtt, samples: clock.samples() });
                            }
                        }
                        ServerFrame::Error { code, msg } => {
                            let message = msg.clone().unwrap_or_else(|| code.clone());
                            if matches!(code.as_str(), "denied" | "rate") {
                                self.emit(JamEvent::Notice { code, message });
                            } else {
                                return End::Refused(message);
                            }
                        }
                        ServerFrame::Ended => return End::Done(Some("the host ended the jam session".into())),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_codes_are_unambiguous() {
        for _ in 0..50 {
            let code = new_code();
            assert_eq!(normalize_code(&code).as_deref(), Some(code.as_str()));
        }
        assert_eq!(normalize_code(" abc-234 ").as_deref(), Some("ABC234"));
        assert_eq!(normalize_code("ABC23O"), None);
        assert_eq!(normalize_code("ABC2345"), None);
    }

    #[test]
    fn relay_urls_must_be_websockets() {
        assert_eq!(normalize_relay_url(" ws://localhost:8787/ ").as_deref(), Some("ws://localhost:8787"));
        assert_eq!(normalize_relay_url("wss://jam.example.com/base").as_deref(), Some("wss://jam.example.com/base"));
        assert_eq!(normalize_relay_url("https://jam.example.com"), None);
        assert_eq!(normalize_relay_url("not a url"), None);
        assert_eq!(normalize_relay_url("ws://user:pass@jam.example.com"), None);
        assert_eq!(normalize_relay_url("ws://jam.example.com"), None, "internet jam requires wss");
        assert_eq!(normalize_relay_url("ws://127.0.0.1:8787").as_deref(), Some("ws://127.0.0.1:8787"));
        assert_eq!(normalize_relay_url("ws://[::1]:8787").as_deref(), Some("ws://[::1]:8787"));
        assert_eq!(normalize_relay_url("wss://jam.example.com/?token=x"), None);
        assert_eq!(normalize_relay_url("wss://jam.example.com/#frag"), None);
        assert_eq!(normalize_relay_url(&format!("wss://jam.example.com/{}", "a".repeat(600))), None);
    }

    #[test]
    fn session_tokens_are_128_bits_from_the_os_rng() {
        let first = random_session_token().expect("OS RNG token");
        let second = random_session_token().expect("OS RNG token");
        assert_eq!(first.len(), 32);
        assert_eq!(first.len() * 4, 128);
        assert!(first.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn socket_and_invite_urls_carry_room_parameters() {
        let socket = socket_url("ws://localhost:8787", "abc234", true, "A listener").unwrap_or_default();
        assert!(socket.starts_with("ws://localhost:8787/jam/ABC234?"));
        assert!(socket.contains("create=1"));
        assert!(socket.contains("name=A+listener"));
        assert_eq!(invite_link("ws://localhost:8787", "abc234").as_deref(), Some("http://localhost:8787/jam/ABC234"));
        assert_eq!(
            invite_link("wss://jam.example.com", "abc234").as_deref(),
            Some("https://jam.example.com/jam/ABC234")
        );
    }

    #[test]
    fn clock_estimator_uses_fastest_half_median() {
        let mut clock = ClockEstimator::default();
        for (t1, host_delay, back_delay) in [(0, 10, 10), (100, 11, 11), (200, 12, 12), (300, 15, 15), (400, 100, 100)]
        {
            let t2 = t1 + 100 + host_delay;
            let t3 = t2 + 1;
            let t4 = t1 + host_delay + back_delay;
            clock.add(t1, t2, t3, t4);
        }
        assert_eq!(clock.offset_ms(), 100);
        assert_eq!(clock.rtt_ms(), 21);
    }

    fn track() -> JamTrack {
        JamTrack {
            key: "netease:42".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            duration_ms: 180_000,
            source: JamTrackSource::Online {
                provider: "netease".into(),
                id: "42".into(),
                info: JamOnlineInfo::default(),
                cover_url: Some("https://example.com/cover.jpg".into()),
            },
        }
    }

    #[test]
    fn validation_accepts_safe_online_tracks() {
        assert!(validate_track(&track()));
        assert!(JamCommand::Add { track: track() }.valid());
        let local = JamTrack { source: JamTrackSource::Local, ..track() };
        assert!(validate_track(&local));
        assert!(!JamCommand::Add { track: local }.valid());
    }

    #[test]
    fn validation_rejects_bad_cover_and_control_chars() {
        let mut bad = track();
        bad.title = "bad\nname".into();
        assert!(!validate_track(&bad));
        let mut bad = track();
        bad.source = JamTrackSource::Online {
            provider: "netease".into(),
            id: "42".into(),
            info: JamOnlineInfo::default(),
            cover_url: Some("file:///secret.jpg".into()),
        };
        assert!(!validate_track(&bad));
    }

    #[test]
    fn tick_projection_uses_server_clock_and_speed() {
        let tick = JamTick {
            current_key: "x".into(),
            position_ms: 1000,
            at_server_ms: 10_000,
            playing: true,
            speed: 1.5,
            revision: 2,
        };
        assert_eq!(tick.position_at(11_000), 2500);
        let paused = JamTick { playing: false, ..tick };
        assert_eq!(paused.position_at(20_000), 1000);
    }
}
