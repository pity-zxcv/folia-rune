// crates/folia-app-rune/tests/mod_media_bridge_fixture.rs
// End-to-end fixture for the folia-mod media bridge's data: URL serving —
// upstream Chromium plays data: audio natively; the rune port decodes it at
// rewrite time (folia-omni) and serves it over the loopback bridge. This
// drives the exact pair the playback pipeline uses: rewrite in omni, ranged
// fetch against the live bridge.

use folia_app_rune::mod_media_bridge::MediaBridge;

#[test]
fn data_url_roundtrips_through_rewrite_and_bridge() {
    // A small but real WAV header + silence, base64 of: RIFF....WAVEfmt
    let wav = {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&36u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // pcm
        bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 400]);
        bytes
    };
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for chunk in wav.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (a << 16) | (b << 8) | c;
        b64.push(TABLE[(n >> 18) as usize & 63] as char);
        b64.push(TABLE[(n >> 12) as usize & 63] as char);
        b64.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        b64.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    let original = format!("data:audio/wav;base64,{b64}");

    let bridge = MediaBridge::start().expect("bridge binds");
    folia_omni::set_media_bridge_base(Some(bridge.base_url()));

    // The pipeline's first move: the folium backend rewrites the source URL.
    let rewritten = folia_omni::rewrite_mod_media_url(&original);
    assert!(rewritten.starts_with(&format!("{}/data/", bridge.base_url())), "rewrites to the bridge: {rewritten}");
    assert_ne!(rewritten, original);

    // Full fetch — the pipeline's initial probe.
    let response = ureq_get(&rewritten, None);
    assert_eq!(response.status, 200, "full body status");
    assert_eq!(response.body, wav, "full body round-trips byte-exact");
    assert!(response.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v == "audio/wav"), "mime survives: {:?}", response.headers);

    // Ranged fetch — the progressive downloader's steady state.
    let ranged = ureq_get(&rewritten, Some("bytes=100-199"));
    assert_eq!(ranged.status, 206, "ranged status");
    assert_eq!(ranged.body, wav[100..=199].to_vec(), "ranged slice exact");
    // Suffix form.
    let suffix = ureq_get(&rewritten, Some("bytes=-50"));
    assert_eq!(suffix.status, 206, "suffix status");
    assert_eq!(suffix.body, wav[wav.len() - 50..].to_vec(), "suffix tail exact");
    // Unsatisfiable.
    let bad = ureq_get(&rewritten, Some("bytes=99999-"));
    assert_eq!(bad.status, 416, "unsatisfiable range");
}

#[test]
fn mod_streaming_response_sends_head_and_first_bytes_before_eof() {
    use std::io::{Read, Write};
    use std::sync::Arc;

    use folia_mods::validate_manifest;
    use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
    use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
    use serde_json::Value;

    struct Host;
    impl MainEntryHost for Host {
        fn invoke(&self, _mod_id: &str, service: &str, action: &str, _payload: &Value) -> String {
            match (service, action) {
                ("media", "serveRegistered") | ("media", "serveReleased") => ok_envelope(Value::Null),
                _ => err_envelope(format!("{service}.{action} unavailable")),
            }
        }
    }

    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-media-bridge-stream-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"bridge\",\"name\":\"Bridge\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"sources\":[{\"id\":\"bridge\",\"name\":{\"en\":\"Bridge\"},\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) { folium.sources.register({ id: 'bridge', displayName: { en: 'Bridge' }, capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'data:audio/wav;base64,AA==', quality: 'standard' }) } } }); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("index.cjs"),
        r#"module.exports = function activate(api) {
    let finishDownload = null;
    api.rpc.handle('finish', () => {
        if (finishDownload) finishDownload();
        return true;
    });
    api.media.serve('audio', () => {
        const pieces = (async function* () {
            yield new Uint8Array([1, 2, 3]);
            await new Promise((resolve) => { finishDownload = resolve; });
            yield new Uint8Array([4, 5]);
        })();
        return new Response(ReadableStream.from(pieces), {
            status: 206,
            headers: { 'content-type': 'audio/webm', 'content-range': 'bytes 0-4/5', 'content-length': '5' },
        });
    });
};
"#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_host = Arc::new(Host);
    let (runtime, report) = ModRuntime::start(validation.manifest.unwrap(), root, config).unwrap();
    assert!(report.main_executed, "main entry did not activate: {:?}", report.warnings);

    let bridge = MediaBridge::start().expect("bridge binds");
    let mut runtimes = std::collections::BTreeMap::new();
    runtimes.insert("bridge".to_owned(), runtime.clone());
    bridge.set_runtimes(runtimes);

    let mut socket = std::net::TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
    socket.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
    write!(
        socket,
        "GET /m/bridge/audio/song/high?once=k HTTP/1.1\r\nhost: 127.0.0.1\r\nrange: bytes=0-4\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    socket.flush().unwrap();

    // Before the mod body reaches EOF, Chromium's protocol-handler equivalent must already have
    // emitted the response head and whatever prefix the stream produced. The old drain bridge could
    // not reach this point at all: its response head waited for the gated EOF.
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() < 8192, "response head did not terminate");
    }
    let head_text = String::from_utf8_lossy(&head);
    assert!(head_text.starts_with("HTTP/1.1 206 "), "{head_text}");
    assert_eq!(head_text.to_ascii_lowercase().matches("content-length:").count(), 1, "{head_text}");
    assert!(head_text.to_ascii_lowercase().contains("content-length: 5\r\n"), "{head_text}");

    let mut first = [0u8; 3];
    socket.read_exact(&mut first).unwrap();
    assert_eq!(&first, &[1, 2, 3], "first bytes must arrive before EOF");
    runtime.invoke_main_rpc("finish", vec![]).unwrap();
    let mut rest = Vec::new();
    socket.read_to_end(&mut rest).unwrap();
    assert_eq!(rest, vec![4, 5], "remaining bytes after release: {rest:?}");

    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
}

struct TestResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn ureq_get(url: &str, range: Option<&str>) -> TestResponse {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://127.0.0.1:").unwrap();
    let (port, path) = rest.split_once('/').unwrap();
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port.parse().unwrap())).unwrap();
    let range_line = range.map(|r| format!("range: {r}\r\n")).unwrap_or_default();
    write!(stream, "GET /{path} HTTP/1.1\r\nhost: 127.0.0.1\r\n{range_line}connection: close\r\n\r\n").unwrap();
    let mut wire = Vec::new();
    stream.read_to_end(&mut wire).unwrap();
    let split = wire.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&wire[..split]).to_owned();
    let status: u16 = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    let headers = head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':').map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())))
        .collect();
    TestResponse { status, headers, body: wire[split + 4..].to_vec() }
}
