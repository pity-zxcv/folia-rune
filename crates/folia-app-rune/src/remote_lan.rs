//! LAN phone remote + listen-together server.
//!
//! Off by default (`remote.phone_enabled = false`): no socket is created while disabled.
//! Turning phone remote on is the explicit LAN opt-in; a random pairing token protects
//! every route (the page/API/audio links carry it), and the listening audio route needs the
//! separate `remote.listen_enabled` opt-in on top of the phone server.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use folia_player::PlayerState;
use rune::TextStyle;

use crate::state::AppState;

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024;
const MAX_QUERY_BYTES: usize = 1024;
const MAX_QUEUED_COMMANDS: usize = 64;
const AUTH_FAILURE_LIMIT: u32 = 5;
const AUTH_WINDOW: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhoneRemoteState {
    pub running: bool,
    pub port: Option<u16>,
    pub lan_ip: Option<String>,
    pub pairing_token: Option<String>,
    pub bind_addr: Option<String>,
    pub link: Option<String>,
    pub listen_link: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PhoneCommand {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    Seek(f64),
    Volume(f32),
    Shuffle,
    CycleRepeat,
    Jump(usize),
}

struct ServerHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    port: u16,
    bind_addr: Ipv4Addr,
    token: String,
    link: String,
    listen_link: String,
    lan_ip: String,
}

static SERVER: Mutex<Option<ServerHandle>> = Mutex::new(None);
static LISTEN_ENABLED: AtomicBool = AtomicBool::new(false);
static COMMANDS: Mutex<Vec<PhoneCommand>> = Mutex::new(Vec::new());
static SNAPSHOT: Mutex<serde_json::Value> = Mutex::new(serde_json::Value::Null);
static CURRENT_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
static AUTH_LIMITER: LazyLock<AuthLimiter> = LazyLock::new(AuthLimiter::default);

#[derive(Default)]
struct AuthLimiter {
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl AuthLimiter {
    fn retry_after(&self, peer: IpAddr, now: Instant) -> Option<u64> {
        let mut guard = self.failures.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.retain(|_, (_, started)| now.duration_since(*started) < AUTH_WINDOW);
        guard.get(&peer).and_then(|(count, started)| {
            (*count >= AUTH_FAILURE_LIMIT).then(|| {
                let elapsed = now.duration_since(*started).as_secs();
                AUTH_WINDOW.as_secs().saturating_sub(elapsed).max(1)
            })
        })
    }

    fn record_failure(&self, peer: IpAddr, now: Instant) {
        let mut guard = self.failures.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.entry(peer).or_insert((0, now));
        if now.duration_since(entry.1) >= AUTH_WINDOW {
            *entry = (1, now);
        } else {
            entry.0 = entry.0.saturating_add(1);
        }
    }

    fn record_success(&self, peer: IpAddr) {
        self.failures.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&peer);
    }
}

fn wake() {
    if let Some(waker) = crate::SCAN_WAKER.get() {
        waker();
    }
}

/// Random pairing token for this run: 128 bits from the OS RNG (32 lowercase hex chars).
/// Persisted nowhere: a restart invalidates old links. Fails closed when the OS RNG is
/// unavailable instead of falling back to a predictable time/pid seed.
pub fn new_pairing_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|error| format!("OS RNG unavailable: {error}"))?;
    let mut token = String::with_capacity(32);
    for byte in bytes {
        token.push_str(&format!("{byte:02x}"));
    }
    Ok(token)
}

/// Constant-time token comparison (length is fixed at 32, comparison folds every byte).
fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

fn safe_bind_address(lan_access: bool) -> Ipv4Addr {
    if lan_access { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST }
}

/// The LAN address phones should use in the pairing link. UDP connect does not send a
/// packet; it only asks the routing table which local interface reaches the LAN.
fn lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    for target in ["192.168.1.1:80", "10.0.0.1:80", "172.16.0.1:80"] {
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(local) = socket.local_addr()
            && let std::net::IpAddr::V4(ip) = local.ip()
            && !ip.is_loopback()
            && !ip.is_unspecified()
            && !ip.is_link_local()
        {
            return Some(ip);
        }
    }
    None
}

fn local_lan_ip_string() -> String {
    lan_ipv4().map(|ip| ip.to_string()).unwrap_or_else(|| "127.0.0.1".to_owned())
}

fn free_port(start: u16, bind_addr: Ipv4Addr) -> Result<(TcpListener, u16), std::io::Error> {
    let mut last_error = None;
    for offset in 0u16..10 {
        let Some(port) = start.checked_add(offset) else { break };
        match TcpListener::bind((bind_addr, port)) {
            Ok(listener) => return Ok((listener, port)),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| std::io::Error::other("no port available")))
}

/// Start (or restart) the phone server when `remote.phone_enabled` is on. A disabled
/// setting always stops any running listener; enabling generates a session pairing token.
pub fn reconcile(state: &mut AppState) {
    let want = state.settings.remote.phone_enabled;
    LISTEN_ENABLED.store(want && state.settings.remote.listen_enabled, Ordering::Release);
    if !want {
        stop_server();
        state.remote_phone.running = false;
        state.remote_phone.port = None;
        state.remote_phone.bind_addr = None;
        state.remote_phone.link = None;
        state.remote_phone.listen_link = None;
        state.remote_phone.error = None;
        return;
    }
    if state.remote_phone.pairing_token.is_none() {
        match new_pairing_token() {
            Ok(token) => state.remote_phone.pairing_token = Some(token),
            Err(error) => {
                stop_server();
                state.remote_phone.running = false;
                state.remote_phone.error = Some(format!("Phone remote cannot start securely: {error}"));
                return;
            }
        }
    }
    let token = state.remote_phone.pairing_token.clone().unwrap_or_default();
    let desired_port = state.settings.remote.phone_port.max(1024);
    let lan_access = state.settings.remote.phone_lan_enabled;
    let bind_addr = safe_bind_address(lan_access);
    let already_running_same = {
        let guard = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.as_ref().is_some_and(|handle| {
            handle.bind_addr == bind_addr
                && handle.port >= desired_port
                && handle.port < desired_port.saturating_add(10)
                && constant_time_eq(&handle.token, &token)
        })
    };
    if !already_running_same {
        stop_server();
        let (listener, port) = match free_port(desired_port, bind_addr) {
            Ok(found) => found,
            Err(error) => {
                state.remote_phone.running = false;
                state.remote_phone.error = Some(format!("Phone remote could not bind: {error}"));
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let thread_token = token.clone();
        let lan = if lan_access { local_lan_ip_string() } else { "127.0.0.1".to_owned() };
        let thread = std::thread::Builder::new()
            .name("folia-phone-remote".to_owned())
            .spawn(move || serve(listener, stop_thread, thread_token))
            .ok();
        let link = format!("http://{lan}:{port}/?token={token}");
        let listen_link = format!("http://{lan}:{port}/listen?token={token}");
        state.remote_phone = PhoneRemoteState {
            running: true,
            port: Some(port),
            lan_ip: Some(lan.clone()),
            pairing_token: Some(token.clone()),
            bind_addr: Some(bind_addr.to_string()),
            link: Some(link.clone()),
            listen_link: Some(listen_link.clone()),
            error: None,
        };
        *SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some(ServerHandle { stop, thread, port, bind_addr, token, link, listen_link, lan_ip: lan });
    } else if let Some(handle) = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref() {
        state.remote_phone.running = true;
        state.remote_phone.port = Some(handle.port);
        state.remote_phone.lan_ip = Some(handle.lan_ip.clone());
        state.remote_phone.pairing_token = Some(handle.token.clone());
        state.remote_phone.bind_addr = Some(handle.bind_addr.to_string());
        state.remote_phone.link = Some(handle.link.clone());
        state.remote_phone.listen_link = Some(handle.listen_link.clone());
        state.remote_phone.error = None;
    }
}

fn stop_server() {
    let handle = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    if let Some(mut handle) = handle {
        handle.stop.store(true, Ordering::Release);
        if let Some(thread) = handle.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Per-tick service pump: reconcile server state with the opt-in settings, apply
/// commands received from paired phones, and refresh the JSON state snapshot.
pub fn sync(state: &mut AppState, _tx: &mut rune::Tx) {
    reconcile(state);
    pump_commands(state);
    let status = *state.playback.status();
    let track = state.playback.current().cloned();
    let queue: Vec<serde_json::Value> = state
        .queue
        .iter()
        .skip(state.queue_index.map_or(0, |index| index + 1))
        .take(20)
        .filter_map(|id| state.queue_tracks.iter().find(|track| track.id == *id))
        .map(|track| serde_json::json!({"title": track.title, "artist": track.artist.clone().unwrap_or_default()}))
        .collect();
    let snapshot = serde_json::json!({
        "playing": status.state == PlayerState::Playing,
        "state": match status.state {
            PlayerState::Playing => "playing",
            PlayerState::Paused => "paused",
            _ => "stopped",
        },
        "title": track.as_ref().map(|track| track.title.clone()).unwrap_or_default(),
        "artist": track.as_ref().and_then(|track| track.artist.clone()).unwrap_or_default(),
        "album": track.as_ref().and_then(|track| track.album.clone()).unwrap_or_default(),
        "position": status.position,
        "duration": status.duration,
        "volume": state.settings.playback.volume,
        "muted": state.settings.playback.muted,
        "queue": queue,
        "listen_enabled": LISTEN_ENABLED.load(Ordering::Acquire),
        "local_track": track.as_ref().is_some_and(|track| track.online.is_none()),
    });
    *SNAPSHOT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = snapshot;
    let path = track
        .as_ref()
        .filter(|track| track.online.is_none())
        .and_then(|track| safe_audio_path(&track.path));
    *CURRENT_PATH.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = path;
}

/// Apply queued phone commands to playback on the UI thread.
pub fn pump_commands(state: &mut AppState) {
    let commands: Vec<PhoneCommand> = {
        let mut queue = COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *queue)
    };
    for command in commands {
        match command {
            PhoneCommand::Toggle => {
                if matches!(state.playback.status().state, PlayerState::Playing) {
                    state.pause_playback();
                } else {
                    state.resume_playback();
                }
            }
            PhoneCommand::Play => state.resume_playback(),
            PhoneCommand::Pause => state.pause_playback(),
            PhoneCommand::Next => state.advance_queue(true),
            PhoneCommand::Previous => state.advance_queue(false),
            PhoneCommand::Seek(seconds) => state.seek_to_time(seconds.max(0.0), false),
            PhoneCommand::Volume(volume) => state.set_volume(volume.clamp(0.0, 1.0)),
            PhoneCommand::Shuffle => state.shuffle_queue(),
            PhoneCommand::CycleRepeat => state.cycle_loop_mode(),
            PhoneCommand::Jump(index) => state.play_queue_position(index),
        }
    }
}

fn serve(listener: TcpListener, stop: Arc<AtomicBool>, token: String) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, peer)) => {
                let token = token.clone();
                let _ = handle_connection(stream, &token, peer.ip());
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParseError {
    BadRequest,
    TooLarge,
}

fn parse_request(stream: &mut TcpStream) -> Result<Request, ParseError> {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut header_end = None;
    loop {
        let read = match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
            Err(_) => return Err(ParseError::BadRequest),
        };
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_REQUEST_BYTES {
            return Err(ParseError::TooLarge);
        }
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = Some(position);
            break;
        }
    }
    let header_end = header_end.ok_or(ParseError::BadRequest)?;
    if header_end > MAX_HEADER_BYTES {
        return Err(ParseError::TooLarge);
    }
    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = head.lines();
    let request_line = lines.next().ok_or(ParseError::BadRequest)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or(ParseError::BadRequest)?.to_uppercase();
    let target = parts.next().ok_or(ParseError::BadRequest)?;
    if target.len() > MAX_QUERY_BYTES + 256 || method.len() > 16 {
        return Err(ParseError::TooLarge);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path.len() > 512 || query.len() > MAX_QUERY_BYTES {
        return Err(ParseError::TooLarge);
    }
    let content_length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(ParseError::TooLarge);
    }
    let body_start = header_end + 4;
    while buffer.len() < body_start + content_length {
        let read = match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
            Err(_) => return Err(ParseError::BadRequest),
        };
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_REQUEST_BYTES {
            return Err(ParseError::TooLarge);
        }
    }
    let body_end = (body_start + content_length).min(buffer.len());
    let body = String::from_utf8_lossy(&buffer[body_start..body_end]).into_owned();
    Ok(Request { method, path: path.to_owned(), query: query.to_owned(), body })
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == name {
            return Some(percent_decode(value));
        }
    }
    None
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(decoded) = u8::from_str_radix(&value[index + 1..index + 3], 16)
        {
            out.push(decoded);
            index += 3;
            continue;
        }
        out.push(if bytes[index] == b'+' { b' ' } else { bytes[index] });
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8], extra_headers: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra_headers}\r\n",
        body.len()
    );
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn json_response(stream: &mut TcpStream, status: &str, value: serde_json::Value) {
    respond(stream, status, "application/json; charset=utf-8", value.to_string().as_bytes(), "");
}

fn authorized(request: &Request, token: &str) -> bool {
    ["token", "t"]
        .iter()
        .filter_map(|name| query_param(&request.query, name))
        .any(|candidate| constant_time_eq(&candidate, token))
}

fn has_traversal(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("..")
        || lower.contains('\\')
        || lower.contains('\0')
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
        || lower.contains("%00")
}

fn safe_audio_path(path: &std::path::Path) -> Option<PathBuf> {
    if path.components().any(|component| matches!(component, std::path::Component::ParentDir)) {
        return None;
    }
    let extension = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase)?;
    if !matches!(extension.as_str(), "mp3" | "flac" | "m4a" | "aac" | "wav" | "ogg" | "opus") {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    canonical.is_file().then_some(canonical)
}

fn handle_connection(mut stream: TcpStream, token: &str, peer: IpAddr) -> std::io::Result<()> {
    let request = match parse_request(&mut stream) {
        Ok(request) => request,
        Err(ParseError::TooLarge) => {
            json_response(&mut stream, "413 Payload Too Large", serde_json::json!({"ok": false, "error": "request too large"}));
            return Ok(());
        }
        Err(ParseError::BadRequest) => {
            json_response(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "malformed request"}));
            return Ok(());
        }
    };
    // No route serves arbitrary files: reject traversal syntax before routing (and never
    // accept a path/filename from the request for the audio route).
    if has_traversal(&request.path) || has_traversal(&request.query) {
        json_response(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"}));
        return Ok(());
    }
    let now = Instant::now();
    if let Some(retry_after) = AUTH_LIMITER.retry_after(peer, now) {
        respond(
            &mut stream,
            "429 Too Many Requests",
            "application/json; charset=utf-8",
            serde_json::json!({"ok": false, "error": "too many failed pairing attempts"}).to_string().as_bytes(),
            &format!("Retry-After: {retry_after}\r\n"),
        );
        return Ok(());
    };
    if !authorized(&request, token) {
        AUTH_LIMITER.record_failure(peer, now);
        json_response(&mut stream, "401 Unauthorized", serde_json::json!({"ok": false, "error": "pairing token required"}));
        return Ok(());
    }
    AUTH_LIMITER.record_success(peer);
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") | ("GET", "/remote") => {
            let html = remote_page_html(token);
            respond(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes(), "");
        }
        ("GET", "/listen") => {
            if !LISTEN_ENABLED.load(Ordering::Acquire) {
                json_response(&mut stream, "403 Forbidden", serde_json::json!({"ok": false, "error": "listen together is off"}));
                return Ok(());
            }
            let html = listen_page_html(token);
            respond(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes(), "");
        }
        ("GET", "/api/state") => {
            let snapshot = {
                let guard = SNAPSHOT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.clone()
            };
            json_response(&mut stream, "200 OK", snapshot);
        }
        ("POST", "/api/command") => {
            let queued = COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).len();
            if queued >= MAX_QUEUED_COMMANDS {
                json_response(&mut stream, "429 Too Many Requests", serde_json::json!({"ok": false, "error": "command queue full"}));
                return Ok(());
            }
            match parse_phone_command(&request) {
                Some(command) => {
                    COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(command);
                    wake();
                    json_response(&mut stream, "200 OK", serde_json::json!({"ok": true}));
                }
                None => json_response(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "unknown command"})),
            }
        }
        ("GET", "/api/audio") => {
            if !LISTEN_ENABLED.load(Ordering::Acquire) {
                json_response(&mut stream, "403 Forbidden", serde_json::json!({"ok": false, "error": "listen together is off"}));
                return Ok(());
            }
            let path = CURRENT_PATH.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone().and_then(|path| safe_audio_path(&path));
            let Some(path) = path else {
                json_response(&mut stream, "503 Service Unavailable", serde_json::json!({"ok": false, "error": "no local track is playing"}));
                return Ok(());
            };
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let content_type = match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
                        Some("mp3") => "audio/mpeg",
                        Some("flac") => "audio/flac",
                        Some("m4a") | Some("aac") => "audio/mp4",
                        Some("wav") => "audio/wav",
                        Some("ogg") | Some("opus") => "audio/ogg",
                        _ => "application/octet-stream",
                    };
                    respond(&mut stream, "200 OK", content_type, &bytes, "Accept-Ranges: none\r\n");
                }
                Err(error) => {
                    json_response(
                        &mut stream,
                        "503 Service Unavailable",
                        serde_json::json!({"ok": false, "error": error.to_string()}),
                    );
                }
            }
        }
        ("OPTIONS", _) => respond(&mut stream, "204 No Content", "text/plain", b"", "Allow: GET, POST, OPTIONS\r\n"),
        _ => json_response(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
    }
    Ok(())
}

fn parse_phone_command(request: &Request) -> Option<PhoneCommand> {
    let json: Option<serde_json::Value> = serde_json::from_str(&request.body).ok();
    let action = json
        .as_ref()
        .and_then(|value| value.get("action"))
        .and_then(|value| value.as_str())
        .map(str::to_owned)
        .or_else(|| query_param(&request.query, "action"))
        .or_else(|| {
            request.body.split('&').find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                (key == "action").then(|| percent_decode(value))
            })
        })?
        .to_ascii_lowercase();
    let number = |name: &str| -> Option<f64> {
        json.as_ref()
            .and_then(|value| value.get(name))
            .and_then(|value| value.as_f64().or_else(|| value.as_str().and_then(|text| text.parse().ok())))
            .or_else(|| query_param(&request.query, name).and_then(|text| text.parse().ok()))
            .or_else(|| {
                request.body.split('&').find_map(|pair| {
                    let (key, value) = pair.split_once('=')?;
                    (key == name).then(|| percent_decode(value).parse().ok()).flatten()
                })
            })
    };
    Some(match action.as_str() {
        "toggle" | "play-pause" | "play_pause" => PhoneCommand::Toggle,
        "play" => PhoneCommand::Play,
        "pause" => PhoneCommand::Pause,
        "next" => PhoneCommand::Next,
        "previous" | "prev" => PhoneCommand::Previous,
        "seek" => PhoneCommand::Seek(number("position").or_else(|| number("value")).unwrap_or(0.0)),
        "volume" => PhoneCommand::Volume(number("value").or_else(|| number("volume")).unwrap_or(0.5) as f32),
        "shuffle" => PhoneCommand::Shuffle,
        "repeat" => PhoneCommand::CycleRepeat,
        "jump" => PhoneCommand::Jump(number("index").or_else(|| number("value")).unwrap_or(0.0).max(0.0) as usize),
        _ => return None,
    })
}

fn remote_page_html(token: &str) -> String {
    let token_js = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Folia Remote</title>
<style>body{{font-family:system-ui,sans-serif;background:#14141c;color:#f4f4f5;margin:0;padding:24px;text-align:center}}
button{{font-size:16px;margin:6px;padding:10px 16px;border:0;border-radius:10px;background:#7c5cff;color:white}}
input{{width:90%;padding:8px;border-radius:8px;border:0;margin-top:8px}}h1{{font-size:20px}}</style></head>
<body><h1>Folia Remote</h1><p id="track">Connecting…</p>
<div><button onclick="cmd('toggle')">Play / Pause</button><button onclick="cmd('previous')">Previous</button>
<button onclick="cmd('next')">Next</button><button onclick="cmd('shuffle')">Shuffle</button>
<button onclick="cmd('repeat')">Repeat</button></div>
<div><input id="volume" type="range" min="0" max="100" value="70" onchange="cmd('volume',{{value:this.value/100}})"></div>
<div><input id="seek" type="range" min="0" max="100" value="0" onchange="cmd('seek',{{position:this.value}})"></div>
<p id="listen"></p>
<script>
const token = new URLSearchParams(location.search).get('token') || {token_js};
async function cmd(action, extra={{}}) {{
  await fetch('/api/command?token=' + encodeURIComponent(token), {{method:'POST', headers:{{'Content-Type':'application/json'}}, body: JSON.stringify(Object.assign({{action}}, extra))}});
}}
async function poll() {{
  try {{
    const r = await fetch('/api/state?token=' + encodeURIComponent(token));
    const s = await r.json();
    document.getElementById('track').textContent = (s.title || 'Nothing playing') + (s.artist ? ' — ' + s.artist : '');
    const seek = document.getElementById('seek'); seek.max = Math.max(1, s.duration || 1); seek.value = s.position || 0;
    document.getElementById('listen').innerHTML = s.listen_enabled ? '<a style="color:#93c5fd" href="/listen?token=' + encodeURIComponent(token) + '">Listen together</a>' : '';
  }} catch (e) {{}}
}}
setInterval(poll, 1000); poll();
</script></body></html>"#
    )
}

fn listen_page_html(token: &str) -> String {
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Listen together</title></head>
<body style="font-family:system-ui,sans-serif;background:#14141c;color:#f4f4f5;margin:0;padding:24px;text-align:center">
<h1>Listen together</h1><audio controls autoplay style="width:90%" src="/api/audio?token={token}"></audio>
<p>Same Wi-Fi network · alive while Folia runs</p></body></html>"#
    )
}

/// Test/debug helper: the current phone status snapshot.
pub fn status_snapshot() -> Option<(u16, String, String)> {
    let guard = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.as_ref().map(|handle| (handle.port, handle.link.clone(), handle.lan_ip.clone()))
}

/// Render one settings row label helper so the module owns its small text style too.
pub fn phone_status_line(state: &AppState) -> String {
    if !state.settings.remote.phone_enabled {
        return "Off".to_owned();
    }
    if state.remote_phone.running {
        match state.remote_phone.port {
            Some(port) if state.settings.remote.phone_lan_enabled => format!("Running on your LAN (0.0.0.0): port {port}"),
            Some(port) => format!("Running on loopback only (127.0.0.1): port {port}"),
            None => "Running".to_owned(),
        }
    } else if let Some(error) = state.remote_phone.error.as_ref() {
        error.clone()
    } else {
        "Starting…".to_owned()
    }
}

pub fn _style_hint() -> TextStyle {
    TextStyle::new(11.0, 400.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_tokens_are_random_hex_and_unique() {
        let first = new_pairing_token().expect("OS RNG token");
        let second = new_pairing_token().expect("OS RNG token");
        assert_eq!(first.len(), 32);
        assert_eq!(first.len() * 4, 128, "128 bits from the OS RNG");
        assert!(first.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn token_comparison_and_auth_rate_limit_are_constant_time_and_bounded() {
        assert!(constant_time_eq("0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef"));
        assert!(!constant_time_eq("0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdee"));
        assert!(!constant_time_eq("short", "0123456789abcdef0123456789abcdef"));

        let limiter = AuthLimiter::default();
        let peer: IpAddr = "127.0.0.1".parse().unwrap();
        let now = Instant::now();
        for _ in 0..AUTH_FAILURE_LIMIT {
            assert!(limiter.retry_after(peer, now).is_none());
            limiter.record_failure(peer, now);
        }
        assert!(limiter.retry_after(peer, now).is_some(), "sixth attempt is throttled");
        limiter.record_success(peer);
        assert!(limiter.retry_after(peer, now).is_none());
    }

    #[test]
    fn traversal_syntax_and_non_audio_paths_are_rejected() {
        for bad in ["/api/audio/../secret", "/api/audio/%2e%2e/secret", "/api/audio/%2fetc", "/a\\b", "/a%5cb"] {
            assert!(has_traversal(bad), "{bad}");
        }
        assert!(!has_traversal("/api/audio?token=abc"));
        assert!(safe_audio_path(std::path::Path::new("../song.mp3")).is_none());
        assert!(safe_audio_path(std::path::Path::new("secret.txt")).is_none());
    }

    #[test]
    fn request_size_limits_and_malformed_requests_are_bounded() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            let big = format!("GET /api/state?token={} HTTP/1.1\r\nHost: x\r\n\r\n", "a".repeat(2000));
            let _ = stream.write_all(big.as_bytes());
        });
        let (mut server, _) = listener.accept().unwrap();
        assert!(matches!(parse_request(&mut server), Err(ParseError::TooLarge)));
        client.join().unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            let request = format!(
                "POST /api/command?token=x HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY_BYTES + 1
            );
            let _ = stream.write_all(request.as_bytes());
        });
        let (mut server, _) = listener.accept().unwrap();
        assert!(matches!(parse_request(&mut server), Err(ParseError::TooLarge)));
        client.join().unwrap();
    }

    #[test]
    fn phone_command_parsing_supports_json_and_form() {
        let request = Request {
            method: "POST".to_owned(),
            path: "/api/command".to_owned(),
            query: "token=x".to_owned(),
            body: r#"{"action":"volume","value":0.4}"#.to_owned(),
        };
        assert_eq!(parse_phone_command(&request), Some(PhoneCommand::Volume(0.4)));
        let request = Request {
            method: "POST".to_owned(),
            path: "/api/command".to_owned(),
            query: "token=x&action=seek&position=42".to_owned(),
            body: String::new(),
        };
        assert_eq!(parse_phone_command(&request), Some(PhoneCommand::Seek(42.0)));
    }
}
