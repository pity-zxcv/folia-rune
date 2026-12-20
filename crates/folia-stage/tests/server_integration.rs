#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use folia_stage::{BoxFuture, StageBackendError, StagePlayerBackend, StageServerConfig, StageServerHandle};
use hyper::StatusCode;
use serde_json::{Value, json};

fn request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
    extra: &[(&str, &str)],
) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(token) = token {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(content_type) = content_type {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let end = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let headers = String::from_utf8_lossy(&response[..end]).into_owned();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, headers, response[end + 4..].to_vec())
}

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("folia-stage-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn silent_wav(duration_ms: u32) -> Vec<u8> {
    let sample_rate = 8_000_u32;
    let channels = 1_u16;
    let bits_per_sample = 16_u16;
    let frames = u64::from(sample_rate) * u64::from(duration_ms) / 1_000;
    let data_len = (frames * u64::from(channels) * u64::from(bits_per_sample / 8)) as u32;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(44 + data_len as usize, 0);
    bytes
}

#[test]
fn bearer_lyrics_clock_conflict_and_clear_match_stage_contract() {
    let dir = temp_dir("lyrics");
    let server = StageServerHandle::start(StageServerConfig::new("secret", &dir)).unwrap();
    let port = server.port();
    let (status, _, _) = request(port, "GET", "/stage/status", None, None, b"", &[]);
    assert_eq!(status, 401);

    let session = br#"{"title":"Song","artist":"Artist","positionMs":1200,"durationMs":10000}"#;
    let (status, _, body) =
        request(port, "POST", "/stage/lyrics", Some("secret"), Some("application/json"), session, &[]);
    assert_eq!(status, 200);
    let pushed: Value = serde_json::from_slice(&body).unwrap();
    let updated_at = pushed["lyricsSession"]["updatedAt"].as_u64().unwrap();
    assert_eq!(pushed["activeEntryKind"], "lyrics");

    let wrong = format!(r#"{{"sessionUpdatedAt":{},"positionMs":1300}}"#, updated_at + 1);
    let (status, _, _) =
        request(port, "POST", "/stage/lyrics/clock", Some("secret"), Some("application/json"), wrong.as_bytes(), &[]);
    assert_eq!(status, 409);

    let right = format!(r#"{{"sessionUpdatedAt":{},"positionMs":1300,"paused":true}}"#, updated_at);
    let (status, _, body) =
        request(port, "POST", "/stage/lyrics/clock", Some("secret"), Some("application/json"), right.as_bytes(), &[]);
    assert_eq!(status, 200);
    let clock: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(clock["clock"]["positionMs"], 1300);
    assert_eq!(clock["clock"]["paused"], true);
    let snapshot = server.snapshot();
    assert_eq!(snapshot.active_entry_kind.as_deref(), Some("lyrics"));
    assert_eq!(snapshot.stage.lyrics_session.as_ref().and_then(|session| session.clock).map(|clock| clock.position_ms), Some(1300));

    let (status, _, body) = request(port, "DELETE", "/stage/state", Some("secret"), None, b"", &[]);
    assert_eq!(status, 200);
    let cleared: Value = serde_json::from_slice(&body).unwrap();
    assert!(cleared["lyricsSession"].is_null());
    assert!(server.snapshot().stage.lyrics_session.is_none());
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn multipart_media_session_is_stored_and_ranged_without_a_token() {
    let dir = temp_dir("media");
    let server = StageServerHandle::start(StageServerConfig::new("secret", &dir)).unwrap();
    let port = server.port();
    let boundary = "folia-test-boundary";
    let audio = silent_wav(2_000);
    let cover = b"cover-bytes";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nUploaded\r\n").as_bytes(),
    );
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"audioFile\"; filename=\"..\\evil.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    body.extend_from_slice(&audio);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"coverFile\"; filename=\"cover.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes());
    body.extend_from_slice(cover);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let (status, _, response_body) = request(
        port,
        "POST",
        "/stage/session",
        Some("secret"),
        Some("multipart/form-data; boundary=folia-test-boundary"),
        &body,
        &[],
    );
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&response_body));
    let session: Value = serde_json::from_slice(&response_body).unwrap();
    assert_eq!(session["activeEntryKind"], "media");
    assert!(dir.join("sessions").read_dir().unwrap().next().is_some());

    let (status, headers, ranged) =
        request(port, "GET", "/stage/media/current/audio", None, None, b"", &[("Range", "bytes=2-5")]);
    assert_eq!(status, 206);
    assert_eq!(ranged, &audio[2..6]);
    assert!(headers.to_ascii_lowercase().contains(&format!("content-range: bytes 2-5/{}", audio.len())));

    let cover_url = session["mediaSession"]["coverUrl"].as_str().unwrap();
    let cover_path = cover_url.strip_prefix(&format!("http://127.0.0.1:{port}")).unwrap().split('?').next().unwrap();
    let (status, _, cover_bytes) = request(port, "GET", cover_path, None, None, b"", &[]);
    assert_eq!(status, 200);
    assert_eq!(cover_bytes, cover);
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}


#[test]
fn multipart_upload_can_arrive_in_small_chunks_and_embeds_audio_duration() {
    let dir = temp_dir("chunked-metadata");
    let server = StageServerHandle::start(StageServerConfig::new("secret", &dir)).unwrap();
    let port = server.port();
    let audio = silent_wav(2_000);
    let boundary = "folia-chunked-boundary";
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"audioFile\"; filename=\"silent.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    let len = head.len() + audio.len() + tail.len();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "POST /stage/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAuthorization: Bearer secret\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {len}\r\n\r\n"
    )
    .unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    for chunk in audio.chunks(1024) {
        stream.write_all(chunk).unwrap();
        stream.flush().unwrap();
    }
    stream.write_all(tail.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let end = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let status: u16 = String::from_utf8_lossy(&response[..end]).split_whitespace().nth(1).unwrap().parse().unwrap();
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&response[end + 4..]));
    let session: Value = serde_json::from_slice(&response[end + 4..]).unwrap();
    assert_eq!(session["mediaSession"]["durationMs"], 2000);
    assert_eq!(session["mediaSession"]["title"], "Stage Session");
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

struct FakePlayer;
impl StagePlayerBackend for FakePlayer {
    fn status(&self) -> Value {
        json!({"playbackContext":"normal-playback","playerState":"PLAYING","positionMs":10,"durationMs":100,"sampledAtMs":1,"controlCapabilities":{"play":true},"queueCapabilities":{},"queue":{"items":[],"currentIndex":-1,"length":0}})
    }

    fn control<'a>(&'a self, payload: &'a Value) -> BoxFuture<'a, Result<Value, StageBackendError>> {
        Box::pin(async move {
            if payload.get("action").and_then(Value::as_str) == Some("pause") {
                Ok(json!({"accepted":true,"action":"pause"}))
            } else {
                Err(StageBackendError {
                    status: StatusCode::CONFLICT,
                    code: "STAGE_PLAYER_CONTROL_UNSUPPORTED".to_owned(),
                    message: "unsupported".to_owned(),
                })
            }
        })
    }
}

#[test]
fn player_backend_trait_drives_status_and_control_endpoints() {
    let dir = temp_dir("player");
    let mut config = StageServerConfig::new("secret", &dir);
    config.player = Arc::new(FakePlayer);
    let server = StageServerHandle::start(config).unwrap();
    let port = server.port();
    let (status, _, body) = request(port, "GET", "/stage/player/status", Some("secret"), None, b"", &[]);
    assert_eq!(status, 200);
    let player: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(player["playerState"], "PLAYING");

    let (status, _, body) = request(
        port,
        "POST",
        "/stage/player/control",
        Some("secret"),
        Some("application/json"),
        br#"{"action":"pause"}"#,
        &[],
    );
    assert_eq!(status, 200);
    let result: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(result["accepted"], true);
    let (status, _, _) = request(
        port,
        "POST",
        "/stage/player/control",
        Some("secret"),
        Some("application/json"),
        br#"{"action":"explode"}"#,
        &[],
    );
    assert_eq!(status, 409);
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn player_websocket_sends_initial_status_and_broadcasts_events() {
    let dir = temp_dir("websocket");
    let server = StageServerHandle::start(StageServerConfig::new("secret", &dir)).unwrap();
    let url = format!("ws://127.0.0.1:{}/stage/player/ws?token=secret", server.port());
    let (mut socket, _) = tokio_tungstenite::tungstenite::connect(url).unwrap();
    let initial = socket.read().unwrap().into_text().unwrap();
    assert!(
        initial.contains("\"event\":\"STATUS\"")
            || initial.contains("\"event\": \"STATUS\"")
            || initial.contains("STATUS")
    );
    server.broadcast_player_event("PLAYBACK_UPDATED", json!({"positionMs":42}));
    let broadcast = socket.read().unwrap().into_text().unwrap();
    assert!(broadcast.contains("PLAYBACK_UPDATED"));
    assert!(broadcast.contains("42"));
    let broadcast_json: Value = serde_json::from_str(&broadcast).unwrap();
    assert_eq!(broadcast_json["positionMs"], 42);
    assert!(broadcast_json.get("data").is_none());
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}
