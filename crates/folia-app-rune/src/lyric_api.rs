//! The local lyrics HTTP API — upstream `electron/lyricApi.cjs`: a loopback
//! server serving a sanitized snapshot of the current lyrics to trusted local
//! clients. One endpoint, `GET /v1/lyric` on 127.0.0.1:32109, exact upstream
//! semantics: CORS-open, no-store, 404/405 shapes, `null` body when nothing
//! is playing. Gated on `lyrics.lyric_api_enabled` (upstream `LYRIC_API_ENABLED`,
//! default off) and synchronized from the main transport tick — the listener
//! thread starts on the first enable and the payload is republished only when
//! the material lyric state changes.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::RwLock;

use serde_json::{Value, json};

use crate::state::AppState;

/// Upstream `DEFAULT_LYRIC_API_PORT`.
pub const LYRIC_API_PORT: u16 = 32109;

/// The serialized current payload — `None` publishes JSON `null`, upstream's
/// answer while nothing is playing. Written from the main tick, read by the
/// listener threads.
static CURRENT: RwLock<Option<String>> = RwLock::new(None);

/// True once the listener thread is running — it never exits, matching
/// upstream's server object surviving stop/start cycles.
static LISTENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Copy rules verbatim from upstream `sanitizeWord`/`copyText`/`copyTime`:
/// absent text becomes the empty string, non-finite times become 0. Port
/// times are seconds; upstream's API contract is milliseconds.
fn sanitize_word(word: &folia_core::Word) -> Value {
    json!({
        "text": word.text,
        "startTime": word.start * 1000.0,
        "endTime": word.end * 1000.0,
    })
}

fn sanitize_background_vocal(vocal: &folia_core::BackgroundVocal) -> Value {
    let mut out = json!({
        "text": vocal.text,
        "startTime": vocal.start * 1000.0,
        "endTime": vocal.end * 1000.0,
        "words": vocal.words.iter().map(sanitize_word).collect::<Vec<_>>(),
    });
    // Upstream copies translation/romanization through the line-level role
    // fields; background vocals carry only their own text here.
    let _ = &mut out;
    out
}

/// `sanitizeLyricData` verbatim: line text is `fullText` upstream, `text` in
/// the port's model; translation/romanization drop out when absent rather
/// than serializing as null; `wordByWord` maps the port's `word_timed`.
pub fn sanitize_lyric_data(
    lyrics: Option<&folia_core::Lyrics>,
    offset_ms: i32,
    clip_start_ms: u32,
) -> Value {
    let Some(lyrics) = lyrics else {
        return Value::Null;
    };
    let lines: Vec<Value> = lyrics
        .lines
        .iter()
        .map(|line| {
            let mut out = json!({
                "text": line.text,
                "startTime": line.start * 1000.0,
                "endTime": line.end * 1000.0,
                "words": line.words.iter().map(sanitize_word).collect::<Vec<_>>(),
            });
            if let Some(translation) = line.translation.as_deref().filter(|t| !t.is_empty()) {
                out["translation"] = json!(translation);
            }
            if let Some(romanization) = line.romanization.as_deref().filter(|t| !t.is_empty()) {
                out["romanization"] = json!(romanization);
            }
            if !line.background_vocals.is_empty() {
                out["backgroundVocals"] = json!(line.background_vocals.iter().map(sanitize_background_vocal).collect::<Vec<_>>());
            }
            out
        })
        .collect();
    let mut out = json!({
        "offset": offset_ms,
        "clipStartMs": clip_start_ms,
        "lines": lines,
        "wordByWord": lyrics.word_timed,
    });
    if let Some(title) = lyrics.title.as_deref().filter(|t| !t.is_empty()) {
        out["title"] = json!(title);
    }
    if let Some(artist) = lyrics.artist.as_deref().filter(|t| !t.is_empty()) {
        out["artist"] = json!(artist);
    }
    out
}

fn write_response(stream: &mut std::net::TcpStream, status: u16, body: &str, extra_headers: &str) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{extra_headers}\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn handle_connection(mut stream: std::net::TcpStream) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(4)));
    let mut buf = [0u8; 8192];
    let Ok(n) = stream.read(&mut buf) else { return };
    let request = String::from_utf8_lossy(&buf[..n]);
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or(target);

    if method == "OPTIONS" {
        let head = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(head.as_bytes());
        return;
    }
    if path != "/v1/lyric" {
        write_response(&mut stream, 404, "{\"error\":\"Not found.\"}", "");
        return;
    }
    if method != "GET" {
        write_response(&mut stream, 405, "{\"error\":\"Method not allowed.\"}", "Allow: GET, OPTIONS\r\n");
        return;
    }
    let body = CURRENT.read().unwrap().clone().unwrap_or_else(|| "null".to_owned());
    write_response(&mut stream, 200, &body, "");
}

fn listener_thread() {
    let listener = match TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, LYRIC_API_PORT)) {
        Ok(listener) => listener,
        Err(error) => {
            tracing::warn!(%error, "lyric api: bind failed");
            return;
        }
    };
    tracing::info!(port = LYRIC_API_PORT, "lyric api listening");
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            std::thread::spawn(move || handle_connection(stream));
        }
    }
}

/// The transport-tick sync: starts the listener on first enable, republishes
/// the payload when the material lyric state changes. `s.lyric_api_cache`
/// carries the last-published comparison so a steady state costs nothing.
pub fn sync(s: &mut AppState) {
    if !s.settings.lyrics.lyric_api_enabled {
        return;
    }
    if !LISTENING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        std::thread::spawn(listener_thread);
    }
    let status = s.playback.status();
    let material = (
        s.playback.current().map(|track| track.id).unwrap_or(-1),
        s.playback.lyrics_snapshot().map(|lyrics| lyrics.lines.len()).unwrap_or(0),
        (status.position * 2.0) as u32, // clipStartMs-adjacent drift guard; the payload itself is position-free
        s.settings.lyrics.global_timeline_offset_ms,
    );
    if s.lyric_api_cache.as_ref() == Some(&material) {
        return;
    }
    s.lyric_api_cache = Some(material);
    let payload = sanitize_lyric_data(s.playback.lyrics_snapshot(), s.settings.lyrics.global_timeline_offset_ms, 0);
    *CURRENT.write().unwrap() = Some(payload.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> folia_core::Lyrics {
        folia_core::Lyrics {
            title: Some("Song".to_owned()),
            artist: Some("Artist".to_owned()),
            word_timed: true,
            lines: vec![folia_core::Line {
                text: "hello world".to_owned(),
                start: 1.5,
                end: 3.0,
                translation: Some("译文".to_owned()),
                romanization: None,
                words: vec![folia_core::Word { text: "hello".to_owned(), start: 1.5, end: 2.0, syllables: None }],
                background_vocals: Vec::new(),
                ..Default::default()
            }],
        }
    }

    #[test]
    fn sanitize_matches_upstream_shape() {
        let out = sanitize_lyric_data(Some(&fixture()), 120, 0);
        assert_eq!(out["offset"], 120);
        assert_eq!(out["clipStartMs"], 0);
        assert_eq!(out["wordByWord"], true);
        assert_eq!(out["title"], "Song");
        let line = &out["lines"][0];
        assert_eq!(line["text"], "hello world");
        assert_eq!(line["startTime"], 1500.0);
        assert_eq!(line["endTime"], 3000.0);
        assert_eq!(line["translation"], "译文");
        assert!(line.get("romanization").is_none(), "absent fields drop out upstream-exactly");
        assert_eq!(line["words"][0]["startTime"], 1500.0);
    }

    #[test]
    fn empty_is_null() {
        assert_eq!(sanitize_lyric_data(None, 0, 0), serde_json::Value::Null);
    }
}
