// crates/folia-app-rune/src/mod_media_bridge.rs
// The folia-mod:// playback bridge. Upstream, a source mod's audio URLs are
// `folia-mod://<modId>/_media/<name>?…` and Chromium's privileged protocol
// handler serves them to the <audio> element through modProtocol.cjs. The rune
// port has no Chromium: the omni pipeline fetches plain HTTP with reqwest, so
// the scheme needs a bridge. This loopback HTTP server is that bridge — the
// folium backend rewrites folia-mod:// URLs to it (folia-omni
// set_media_bridge_base), and every request is dispatched to the mod runtime's
// serve_media, upstream's exact routing semantics.
//
// Threading contract (MAIN-HOST-API-PORT.md item 3): serve_media blocks on the
// mod worker, so it must never run on the UI or runtime threads. Every
// connection here is handled on its own bridge thread, which is neither.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use folia_mods_runtime::ModRuntime;
use serde_json::{Value, json};

/// Live mod runtimes the bridge dispatches to, by mod id. Refreshed by the
/// supervisor on activation and stop — a stopped mod's handle drops out, and
/// the runtime's own weak-worker semantics answer failure rather than hang.
type Runtimes = Arc<Mutex<BTreeMap<String, ModRuntime>>>;

pub struct MediaBridge {
    port: u16,
    runtimes: Runtimes,
}

impl MediaBridge {
    /// Binds the loopback listener on an ephemeral port and serves forever on
    /// a background thread. Returns None when the bind fails — playback of
    /// online mod sources then degrades to upstream-shaped unavailability.
    pub fn start() -> Option<Arc<Self>> {
        let listener = match TcpListener::bind(("127.0.0.1", 0)) {
            Ok(listener) => listener,
            Err(error) => {
                tracing::warn!(%error, "mod media bridge bind failed");
                return None;
            }
        };
        let port = listener.local_addr().ok()?.port();
        let bridge = Arc::new(MediaBridge { port, runtimes: Arc::new(Mutex::new(BTreeMap::new())) });
        let serve_bridge = bridge.clone();
        std::thread::Builder::new()
            .name("folia-mod-media-bridge".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let bridge = serve_bridge.clone();
                    std::thread::spawn(move || {
                        let _ = handle_conn(stream, bridge);
                    });
                }
            })
            .map_err(|error| tracing::warn!(%error, "mod media bridge spawn failed"))
            .ok()?;
        tracing::info!(port, "mod media bridge listening");
        Some(bridge)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The supervisor refreshes which runtimes media requests can reach.
    pub fn set_runtimes(&self, runtimes: BTreeMap<String, ModRuntime>) {
        *self.runtimes.lock().unwrap_or_else(|error| error.into_inner()) = runtimes;
    }

    fn runtime(&self, mod_id: &str) -> Option<ModRuntime> {
        self.runtimes.lock().unwrap_or_else(|error| error.into_inner()).get(mod_id).cloned()
    }
}

fn handle_conn(mut stream: std::net::TcpStream, bridge: Arc<MediaBridge>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut wire = Vec::<u8>::new();
    let mut chunk = [0u8; 8192];
    // Requests here are bodyless GETs: read through the header terminator.
    loop {
        let n = match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        wire.extend_from_slice(&chunk[..n]);
        if wire.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if wire.len() > 65536 {
            break;
        }
    }
    let head = String::from_utf8_lossy(&wire).to_owned();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let mut range_header = None::<String>;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("range")
        {
            range_header = Some(value.trim().to_owned());
        }
    }
    if method != "GET" {
        return respond(&mut stream, 400, &[], b"Bad request");
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target.to_owned(), String::new()),
    };
    let segments: Vec<String> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| percent_decode(segment))
        .collect();
    // Decoded data: payloads the folium backend registered during rewrite —
    // upstream's <audio> plays data: URLs natively, the reqwest pipeline needs
    // them over HTTP. Ranged like any audio fetch: bytes=n-m, bytes=n-,
    // suffix bytes=-m (upstream modProtocol.cjs clamp rules).
    if segments.first().map(String::as_str) == Some("data") {
        let Some(token) = segments.get(1) else {
            return respond(&mut stream, 404, &[], b"Unknown media route");
        };
        let Some((mime, bytes)) = folia_omni::data_url_payload(token) else {
            return respond(&mut stream, 404, &[], b"Unknown media");
        };
        let total = bytes.len() as u64;
        let mut start = 0u64;
        let mut end = total.saturating_sub(1);
        let mut status = 200u16;
        if let Some(range) = &range_header {
            if let Some(spec) = range.strip_prefix("bytes=") {
                let (first, last) = spec.split_once('-').unwrap_or((spec, ""));
                if first.is_empty() {
                    let suffix = last.parse::<u64>().unwrap_or(0);
                    if suffix == 0 {
                        return respond(&mut stream, 416, &[], b"Range not satisfiable");
                    }
                    start = total.saturating_sub(suffix);
                } else {
                    start = first.parse::<u64>().unwrap_or(0);
                    if !last.is_empty() {
                        end = last.parse::<u64>().unwrap_or(end);
                    }
                }
                if start >= total {
                    return respond(&mut stream, 416, &[], b"Range not satisfiable");
                }
                end = end.min(total - 1);
                status = 206;
            }
        }
        let slice = &bytes[start as usize..=(end as usize).min(bytes.len() - 1)];
        let mut headers = vec![
            ("content-type".to_owned(), mime),
            ("accept-ranges".to_owned(), "bytes".to_owned()),
        ];
        if status == 206 {
            headers.push(("content-range".to_owned(), format!("bytes {start}-{end}/{total}")));
        }
        return respond(&mut stream, status, &headers, slice);
    }
    // The rewrite form: /m/<modId>/<name>/<rest…> for folia-mod://<modId>/_media/<name>/<rest>.
    if segments.first().map(String::as_str) != Some("m") || segments.len() < 3 {
        return respond(&mut stream, 404, &[], b"Unknown media route");
    }
    let mod_id = segments[1].clone();
    let name = segments[2].clone();
    let rest = segments[3..].join("/");
    let Some(runtime) = bridge.runtime(&mod_id) else {
        return respond(&mut stream, 404, &[], b"Unknown media");
    };
    let mut query_map = serde_json::Map::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        query_map.insert(percent_decode(&key.replace('+', " ")), Value::String(percent_decode(&value.replace('+', " "))));
    }
    let mut headers = serde_json::Map::new();
    if let Some(range) = &range_header {
        headers.insert("range".to_owned(), Value::String(range.clone()));
    }
    let request = json!({
        "url": target,
        "path": rest,
        "query": Value::Object(query_map),
        "headers": Value::Object(headers),
        "range": range_header,
    });
    // The dispatch blocks on the mod worker — legal here: this is a bridge
    // connection thread, neither UI nor runtime (upstream's process split).
    let answer = runtime.serve_media(&name, request);
    let parsed = answer
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned).or_else(|| serde_json::to_string(&value).ok()))
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let Some(answer) = parsed else {
        return respond(&mut stream, 502, &[], b"Media handler failed: runtime error");
    };
    if answer.get("found").and_then(Value::as_bool) != Some(true) {
        return respond(&mut stream, 404, &[], b"Unknown media");
    }
    if let Some(failure) = answer.get("failed").and_then(Value::as_str) {
        return respond(&mut stream, 502, &[], format!("Media handler failed: {failure}").as_bytes());
    }
    if answer.get("empty").and_then(Value::as_bool) == Some(true) {
        return respond(&mut stream, 404, &[], b"Not found");
    }
    let raw_status = answer.get("status").and_then(Value::as_u64).unwrap_or(200);
    // Response.error() is status 0 upstream — a network failure, not an HTTP response. HTTP cannot
    // represent that shape faithfully; the deliberate bridge mapping is 502 rather than the old
    // malformed clamped 1xx response.
    if !(100..=599).contains(&raw_status) {
        return respond(&mut stream, 502, &[], b"Media handler network error");
    }
    let status = raw_status as u16;
    let mut headers = Vec::new();
    if let Some(object) = answer.get("headers").and_then(Value::as_object) {
        for (key, value) in object {
            if let Some(value) = value.as_str() {
                headers.push((key.clone(), value.to_owned()));
            }
        }
    }
    if answer.get("streamed").and_then(Value::as_bool) == Some(true) {
        let Some(stream_id) = answer.get("streamId").and_then(Value::as_u64) else {
            return respond(&mut stream, 502, &[], b"Media stream missing");
        };
        respond_head(&mut stream, status, &headers)?;
        return stream_media_body(&mut stream, &runtime, stream_id);
    }
    let body = answer
        .get("bodyBase64")
        .and_then(Value::as_str)
        .map(base64_decode)
        .unwrap_or_default();
    respond(&mut stream, status, &headers, &body)
}

fn stream_media_body(stream: &mut std::net::TcpStream, runtime: &ModRuntime, stream_id: u64) -> std::io::Result<()> {
    loop {
        let pulled = runtime
            .pull_media_stream(stream_id, 64 * 1024)
            .map_err(|error| std::io::Error::other(format!("media stream pull failed: {error}")))?;
        let piece = if pulled.is_string() {
            serde_json::from_str::<Value>(pulled.as_str().unwrap_or_default())
                .map_err(|_| std::io::Error::other("media stream pull returned invalid JSON"))?
        } else {
            pulled
        };
        if piece.get("pending").and_then(Value::as_bool) == Some(true) {
            std::thread::sleep(std::time::Duration::from_millis(4));
            continue;
        }
        if let Some(error) = piece.get("error").and_then(Value::as_str) {
            let _ = runtime.cancel_media_stream(stream_id);
            return Err(std::io::Error::other(format!("media stream failed: {error}")));
        }
        let mut had_chunk = false;
        if let Some(encoded) = piece.get("chunkBase64").and_then(Value::as_str) {
            had_chunk = true;
            let bytes = base64_decode(encoded);
            if let Err(error) = stream.write_all(&bytes).and_then(|_| stream.flush()) {
                // The consumer went away: upstream's reader.cancel reaches the mod so its abort
                // economy can stop the upstream track download instead of filling memory pointlessly.
                let _ = runtime.cancel_media_stream(stream_id);
                return Err(error);
            }
        }
        if piece.get("done").and_then(Value::as_bool) == Some(true) {
            return stream.flush();
        }
        if !had_chunk {
            let _ = runtime.cancel_media_stream(stream_id);
            return Err(std::io::Error::other("media stream pull returned neither bytes nor EOF"));
        }
    }
}

fn respond_head(stream: &mut std::net::TcpStream, status: u16, headers: &[(String, String)]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        502 => "Bad Gateway",
        _ => "Response",
    };
    // Streaming media cannot know a synthetic length up front. The mod's own Content-Length is
    // authoritative (ytm calculates it from the answered range); when absent, close-delimited HTTP
    // is the correct wire shape. Either way the head reaches the decoder before the first byte.
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nconnection: close\r\n");
    let mut has_cache_control = false;
    for (key, value) in headers {
        if key.eq_ignore_ascii_case("cache-control") {
            has_cache_control = true;
        }
        if key.eq_ignore_ascii_case("transfer-encoding") || key.eq_ignore_ascii_case("connection") {
            continue;
        }
        let safe: String = value.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        head.push_str(&format!("{key}: {safe}\r\n"));
    }
    if !has_cache_control {
        head.push_str("cache-control: no-store\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.flush()
}

fn respond(stream: &mut std::net::TcpStream, status: u16, headers: &[(String, String)], body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        502 => "Bad Gateway",
        _ => "Response",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\ncontent-length: {}\r\nconnection: close\r\n", body.len());
    let mut has_cache_control = false;
    for (key, value) in headers {
        if key.eq_ignore_ascii_case("cache-control") {
            has_cache_control = true;
        }
        // The transport length is the drained body's real length. ytm also sets
        // Content-Length inside the mod response; forwarding it as a second
        // header would make every answer carry the field twice.
        if key.eq_ignore_ascii_case("content-length") {
            continue;
        }
        // Header values pass through as the handler shaped them, minus any
        // wire-breaking characters — upstream passes the Response through too.
        let safe: String = value.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        head.push_str(&format!("{key}: {safe}\r\n"));
    }
    if !has_cache_control {
        head.push_str("cache-control: no-store\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn percent_decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 1 && i + 3 <= bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..(i + 3).min(bytes.len())])
                && let Ok(value) = u8::from_str_radix(hex, 16)
            {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base64_decode(text: &str) -> Vec<u8> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255u8; 256];
    for (index, byte) in TABLE.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        if byte == b'=' {
            break;
        }
        let value = lookup[byte as usize];
        if value == 255 {
            continue;
        }
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    out
}
