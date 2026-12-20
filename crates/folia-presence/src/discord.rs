// Minimal Discord Rich Presence IPC client. Discord exposes newline-free framed JSON over
// `discord-ipc-N` named pipes (or Unix sockets): one handshake frame, then `SET_ACTIVITY` commands.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::PresenceTrack;

/// Set FOLIA_DISCORD_CLIENT_ID in the environment while building/running. Like Last.fm, an
/// application id identifies Folia and must be registered by the project; this build stays
/// unavailable rather than borrowing another player's id.
pub fn client_id() -> Option<String> {
    std::env::var("FOLIA_DISCORD_CLIENT_ID")
        .ok()
        .or_else(|| option_env!("FOLIA_DISCORD_CLIENT_ID").map(str::to_owned))
        .filter(|id| !id.trim().is_empty())
}

#[derive(Debug, Clone)]
pub enum DiscordCommand {
    Update(Box<PresenceTrack>),
    Configure { when_paused: bool, buttons: bool },
    Clear,
    Shutdown,
}

enum Pipe {
    #[cfg(windows)]
    File(std::fs::File),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(windows)]
            Self::File(file) => file.read(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buffer),
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(windows)]
            Self::File(file) => file.write(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(windows)]
            Self::File(file) => file.flush(),
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
        }
    }
}

impl Pipe {
    fn try_clone(&self) -> std::io::Result<Self> {
        match self {
            #[cfg(windows)]
            Self::File(file) => file.try_clone().map(Self::File),
            #[cfg(unix)]
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
        }
    }

    fn set_timeouts(&self) -> std::io::Result<()> {
        match self {
            #[cfg(windows)]
            Self::File(_) => Ok(()),
            #[cfg(unix)]
            Self::Unix(stream) => {
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                stream.set_write_timeout(Some(Duration::from_secs(5)))
            }
        }
    }
}

fn pipe_path(index: usize) -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\discord-ipc-{index}")
    }
    #[cfg(unix)]
    {
        let base = std::env::var("XDG_RUNTIME_DIR")
            .or_else(|_| std::env::var("TMPDIR"))
            .or_else(|_| std::env::var("TMP"))
            .or_else(|_| std::env::var("TEMP"))
            .unwrap_or_else(|_| "/tmp".into());
        format!("{base}/discord-ipc-{index}")
    }
}

fn connect() -> std::io::Result<Pipe> {
    let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "Discord IPC pipe not found");
    for index in 0..10 {
        let path = pipe_path(index);
        #[cfg(windows)]
        let attempt = std::fs::OpenOptions::new().read(true).write(true).open(path).map(Pipe::File);
        #[cfg(unix)]
        let attempt = std::os::unix::net::UnixStream::connect(path).map(Pipe::Unix);
        match attempt {
            Ok(pipe) => {
                pipe.set_timeouts()?;
                return Ok(pipe);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

pub fn encode_frame(opcode: u32, payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let mut frame = Vec::with_capacity(body.len() + 8);
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

pub fn decode_frame(frame: &[u8]) -> Option<(u32, Value)> {
    if frame.len() < 8 {
        return None;
    }
    let opcode = u32::from_le_bytes(frame[0..4].try_into().ok()?);
    let len = u32::from_le_bytes(frame[4..8].try_into().ok()?) as usize;
    if frame.len() < 8 + len || len > 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&frame[8..8 + len]).ok().map(|json| (opcode, json))
}

fn read_frame(pipe: &mut Pipe) -> std::io::Result<(u32, Value)> {
    let mut header = [0_u8; 8];
    pipe.read_exact(&mut header)?;
    let len = u32::from_le_bytes(
        header[4..8].try_into().map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "bad frame"))?,
    ) as usize;
    if len > 1024 * 1024 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Discord frame too large"));
    }
    let mut body = vec![0_u8; len];
    pipe.read_exact(&mut body)?;
    let mut frame = header.to_vec();
    frame.extend_from_slice(&body);
    decode_frame(&frame).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid Discord frame"))
}

fn nonce() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    format!("folia-{nanos:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed))
}

pub fn activity(track: &PresenceTrack, buttons: bool) -> Value {
    let artist =
        if track.artists_line.trim().is_empty() { track.scrobble.artist.as_str() } else { track.artists_line.as_str() };
    let state = if track.scrobble.album.as_deref().is_some_and(|album| !album.is_empty()) {
        format!("{artist} — {}", track.scrobble.album.as_deref().unwrap_or_default())
    } else {
        artist.to_owned()
    };
    let mut activity = serde_json::Map::new();
    activity.insert("details".into(), track.scrobble.track.clone().into());
    activity.insert("state".into(), state.chars().take(128).collect::<String>().into());
    if !track.paused && track.position_ms >= 0 {
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
        let start = now.saturating_sub(track.position_ms / 1000);
        let mut timestamps = serde_json::Map::new();
        timestamps.insert("start".into(), start.into());
        if track.duration_ms > 0 {
            timestamps.insert("end".into(), (start + track.duration_ms / 1000).into());
        }
        activity.insert("timestamps".into(), Value::Object(timestamps));
    }
    if let Some(cover) = track.cover_url.as_ref() {
        activity.insert(
            "assets".into(),
            json!({ "large_image": cover, "large_text": track.scrobble.album.clone().unwrap_or_default() }),
        );
    }
    if buttons {
        if let Some(url) = track.scrobble.source_url.as_ref() {
            activity.insert("buttons".into(), json!([{ "label": "Open song", "url": url }]));
        }
    }
    Value::Object(activity)
}

fn command_payload(activity: Option<Value>) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce(),
    })
}

fn write_activity(pipe: &mut Pipe, activity: Option<Value>) -> std::io::Result<()> {
    pipe.write_all(&encode_frame(1, &command_payload(activity)))?;
    pipe.flush()
}

fn handshake(pipe: &mut Pipe, client_id: &str) -> std::io::Result<()> {
    pipe.write_all(&encode_frame(0, &json!({ "v": 1, "client_id": client_id })))?;
    pipe.flush()?;
    // Discord answers with a READY frame. Any malformed or closed pipe is a reconnect condition.
    // Bound the wait: a stale local IPC endpoint can accept a connection without
    // ever answering, which must not pin the presence worker indefinitely.
    let mut reader = pipe.try_clone()?;
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("folia-discord-handshake".to_owned())
        .spawn(move || {
            let _ = tx.send(read_frame(&mut reader).map(|_| ()));
        })?;
    let result = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "Discord IPC handshake timed out"))?;
    let _ = result?;
    Ok(())
}

fn same_card(a: Option<&PresenceTrack>, b: &PresenceTrack) -> bool {
    a.is_some_and(|old| {
        old.scrobble.track == b.scrobble.track
            && old.scrobble.artist == b.scrobble.artist
            && old.scrobble.album == b.scrobble.album
            && old.cover_url == b.cover_url
            && old.paused == b.paused
            && (old.position_ms / 1000 - b.position_ms / 1000).abs() <= 1
    })
}

/// Blocking Discord worker. It reconnects every few seconds after Discord closes or starts and
/// resends the last card, while collapsing repeated updates for the same song.
pub fn run(rx: Receiver<DiscordCommand>, client_id: String) {
    let mut last_track: Option<PresenceTrack> = None;
    let mut when_paused = false;
    let mut buttons = true;
    'outer: loop {
        while let Ok(command) = rx.try_recv() {
            match command {
                DiscordCommand::Update(track) => last_track = Some(*track),
                DiscordCommand::Configure { when_paused: paused, buttons: show } => {
                    when_paused = paused;
                    buttons = show;
                }
                DiscordCommand::Clear => last_track = None,
                DiscordCommand::Shutdown => return,
            }
        }
        if !last_track.as_ref().is_some_and(|track| when_paused || !track.paused) {
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        let mut pipe = match connect().and_then(|mut pipe| {
            handshake(&mut pipe, &client_id)?;
            Ok(pipe)
        }) {
            Ok(pipe) => pipe,
            Err(_) => {
                thread::sleep(Duration::from_secs(5));
                continue;
            }
        };
        let mut sent: Option<PresenceTrack> = None;
        let reconnect_at = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(DiscordCommand::Update(track)) => {
                    if !track.paused || when_paused {
                        last_track = Some(*track);
                    }
                }
                Ok(DiscordCommand::Configure { when_paused: paused, buttons: show }) => {
                    when_paused = paused;
                    buttons = show;
                    sent = None;
                }
                Ok(DiscordCommand::Clear) => {
                    last_track = None;
                    let _ = write_activity(&mut pipe, None);
                }
                Ok(DiscordCommand::Shutdown) => break 'outer,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break 'outer,
            }
            let desired = last_track.as_ref().filter(|track| when_paused || !track.paused).cloned();
            if let Some(track) = desired {
                if !same_card(sent.as_ref(), &track) {
                    if write_activity(&mut pipe, Some(activity(&track, buttons))).is_ok() {
                        sent = Some(track);
                    } else {
                        break;
                    }
                }
            } else if sent.is_some() {
                if write_activity(&mut pipe, None).is_ok() {
                    sent = None;
                } else {
                    break;
                }
            }
            if reconnect_at.elapsed() > Duration::from_secs(30) {
                break;
            }
        }
        drop(pipe);
        thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scrobble;

    fn presence(paused: bool) -> PresenceTrack {
        PresenceTrack {
            scrobble: Scrobble {
                artist: "Artist".into(),
                track: "Song".into(),
                album: Some("Album".into()),
                duration_secs: Some(180),
                started_at: 10,
                source_url: Some("https://music.youtube.com/watch?v=id".into()),
            },
            artists_line: "Artist".into(),
            cover_url: Some("https://example.test/cover.jpg".into()),
            position_ms: 30_000,
            duration_ms: 180_000,
            paused,
        }
    }

    #[test]
    fn ipc_frame_is_little_endian_json() {
        let frame = encode_frame(1, &json!({"a":1}));
        assert_eq!(&frame[..4], &1_u32.to_le_bytes());
        let len = u32::from_le_bytes(frame[4..8].try_into().expect("len")) as usize;
        assert_eq!(frame.len(), len + 8);
        let (opcode, json) = decode_frame(&frame).expect("decode");
        assert_eq!(opcode, 1);
        assert_eq!(json["a"], 1);
    }

    #[test]
    fn activity_omits_timestamps_while_paused_and_includes_button() {
        let paused = activity(&presence(true), true);
        assert!(paused.get("timestamps").is_none());
        assert_eq!(paused["details"], "Song");
        assert_eq!(paused["state"], "Artist — Album");
        assert_eq!(paused["buttons"][0]["url"], "https://music.youtube.com/watch?v=id");
        assert_eq!(paused["assets"]["large_image"], "https://example.test/cover.jpg");
        let playing = activity(&presence(false), true);
        assert!(playing["timestamps"]["start"].as_i64().is_some());
    }
}
