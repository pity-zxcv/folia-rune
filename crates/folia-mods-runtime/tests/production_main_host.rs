//! Production main-entry host: real backing services behind the bridge. Storage/secrets/seal/legacy
//! round-trip on disk in a temp userData; the transport is smoke-tested against a public endpoint
//! when the network reaches it (read-only GET, no credentials), and validated in its failure shapes
//! regardless. DPAPI assertions are Windows-only; elsewhere the sealer reports unavailable, which is
//! itself upstream-shaped.

use serde_json::{Value, json};

use folia_mods_runtime::ProductionMainEntryHost;
use folia_mods_runtime::main_entry_host::MainEntryHost;

fn temp_root(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("folia-pmh-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn invoke(host: &ProductionMainEntryHost, mod_id: &str, service: &str, action: &str, payload: Value) -> Value {
    let text = host.invoke(mod_id, service, action, &payload);
    serde_json::from_str(&text).unwrap()
}

fn ok(envelope: &Value) -> &Value {
    assert_eq!(envelope.get("ok"), Some(&Value::Bool(true)), "envelope: {envelope}");
    envelope.get("result").unwrap()
}

fn err(envelope: &Value) -> String {
    assert_eq!(envelope.get("ok"), Some(&Value::Bool(false)), "envelope: {envelope}");
    envelope.pointer("/error/message").and_then(Value::as_str).unwrap_or_default().to_owned()
}

#[test]
fn storage_round_trips_on_disk() {
    let root = temp_root("storage");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("alpha", vec![], false, vec![], vec![]);
    invoke(&host, "alpha", "storage", "set", json!({ "key": "k", "value": { "n": 1 } }));
    let got = invoke(&host, "alpha", "storage", "get", json!({ "key": "k" }));
    assert_eq!(ok(&got), &json!({ "n": 1 }));
    assert_eq!(ok(&invoke(&host, "alpha", "storage", "has", json!({ "key": "k" }))), &Value::Bool(true));
    assert_eq!(ok(&invoke(&host, "alpha", "storage", "keys", Value::Null)), &json!(["k"]));
    // Persistence is real: a fresh host over the same root reads the value back.
    let host2 = ProductionMainEntryHost::new(root.clone());
    host2.declare_mod("alpha", vec![], false, vec![], vec![]);
    let reread = invoke(&host2, "alpha", "storage", "get", json!({ "key": "k" }));
    assert_eq!(ok(&reread), &json!({ "n": 1 }));
    invoke(&host, "alpha", "storage", "delete", json!({ "key": "k" }));
    assert_eq!(ok(&invoke(&host, "alpha", "storage", "has", json!({ "key": "k" }))), &Value::Bool(false));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn seal_round_trips_through_the_os() {
    let root = temp_root("seal");
    let host = ProductionMainEntryHost::new(root.clone());
    let available = invoke(&host, "m", "seal", "available", Value::Null);
    let available = ok(&available).as_bool().unwrap();
    if cfg!(windows) {
        assert!(available, "DPAPI is always available to a Windows user process");
        let sealed = invoke(&host, "m", "seal", "seal", json!({ "text": "session-token-abc" }));
        let sealed = ok(&sealed).as_str().unwrap().to_owned();
        assert_ne!(sealed, "session-token-abc");
        use base64::Engine;
        let raw = base64::engine::general_purpose::STANDARD.decode(&sealed).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"session"), "ciphertext must not contain the plaintext");
        let opened = invoke(&host, "m", "seal", "open", json!({ "sealed": sealed }));
        assert_eq!(ok(&opened), &Value::String("session-token-abc".to_owned()));
        // Corrupt ciphertext fails rather than answering garbage.
        let broken = invoke(&host, "m", "seal", "open", json!({ "sealed": "AAAA" }));
        assert!(!err(&broken).is_empty());
    } else {
        assert!(!available);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn secrets_persist_os_sealed_and_read_back() {
    let root = temp_root("secrets");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("fnmusic", vec!["password".to_owned()], true, vec![], vec![]);
    // Undeclared keys are refused with upstream's tag.
    let refused = invoke(&host, "fnmusic", "secrets", "set", json!({ "key": "other", "value": "x" }));
    assert!(err(&refused).starts_with("secret-undeclared:"), "got {}", err(&refused));
    invoke(&host, "fnmusic", "secrets", "set", json!({ "key": "password", "value": "s3cr3t" }));
    assert_eq!(ok(&invoke(&host, "fnmusic", "secrets", "has", json!({ "key": "password" }))), &Value::Bool(true));
    assert_eq!(
        ok(&invoke(&host, "fnmusic", "secrets", "get", json!({ "key": "password" }))),
        &Value::String("s3cr3t".to_owned())
    );
    if cfg!(windows) {
        // On disk the value is base64 ciphertext, not the plaintext.
        let text = std::fs::read_to_string(root.join("mods").join("fnmusic").join("secrets.json")).unwrap();
        assert!(!text.contains("s3cr3t"), "secrets file must hold ciphertext only");
    }
    // A fresh host opens the sealed file through the OS binding.
    let host2 = ProductionMainEntryHost::new(root.clone());
    host2.declare_mod("fnmusic", vec!["password".to_owned()], true, vec![], vec![]);
    if cfg!(windows) {
        assert_eq!(
            ok(&invoke(&host2, "fnmusic", "secrets", "get", json!({ "key": "password" }))),
            &Value::String("s3cr3t".to_owned())
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn legacy_store_gates_unclaimed_keys_and_persists() {
    let root = temp_root("legacy");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("fnmusic", vec![], true, vec!["applemusic.session".to_owned()], vec![]);
    let refused = invoke(&host, "fnmusic", "legacy", "set", json!({ "key": "not-claimed", "value": 1 }));
    assert!(err(&refused).starts_with("legacy-key-not-claimed:"));
    invoke(&host, "fnmusic", "legacy", "set", json!({ "key": "applemusic.session", "value": { "token": "t" } }));
    assert_eq!(ok(&invoke(&host, "fnmusic", "legacy", "has", json!({ "key": "applemusic.session" }))), &Value::Bool(true));
    let host2 = ProductionMainEntryHost::new(root.clone());
    host2.declare_mod("fnmusic", vec![], true, vec!["applemusic.session".to_owned()], vec![]);
    assert_eq!(
        ok(&invoke(&host2, "fnmusic", "legacy", "get", json!({ "key": "applemusic.session" }))),
        &json!({ "token": "t" })
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn media_rules_register_add_and_remove_by_id() {
    let root = temp_root("rules");
    let host = ProductionMainEntryHost::new(root.clone());
    let registered = invoke(
        &host,
        "fnmusic",
        "mediaRules",
        "allow",
        json!({ "hosts": ["*.music.apple.com"], "urls": ["https://music.apple.com/a.mp3"], "ttlMs": 60_000 }),
    );
    let id = ok(&registered).get("id").and_then(Value::as_u64).unwrap();
    // The shared table now lets the URL through — what the shell network layer will ask.
    {
        let shared = host.media_rules();
        let mut rules = shared.rules.lock().unwrap();
        assert!(rules.allows("https://music.apple.com/a.mp3", None, Some("media"), &Default::default()));
        assert!(rules.allows("https://a1.music.apple.com/b.mp3", None, Some("media"), &Default::default()));
        assert!(!rules.allows("https://evil.example.com/c.mp3", None, Some("media"), &Default::default()));
    }
    // remove.add(url) — a later-issued URL joins the rule.
    assert_eq!(
        ok(&invoke(&host, "fnmusic", "mediaRules", "addUrl", json!({ "id": id, "url": "https://music.apple.com/late.mp3" }))),
        &Value::Bool(true)
    );
    {
        let shared = host.media_rules();
        let mut rules = shared.rules.lock().unwrap();
        assert!(rules.allows("https://music.apple.com/late.mp3", None, Some("media"), &Default::default()));
    }
    // remove() drops the whole rule.
    invoke(&host, "fnmusic", "mediaRules", "remove", json!({ "id": id }));
    {
        let shared = host.media_rules();
        let mut rules = shared.rules.lock().unwrap();
        assert!(!rules.allows("https://music.apple.com/a.mp3", None, Some("media"), &Default::default()));
    }
    // Mod unload drops everything it registered.
    invoke(&host, "fnmusic", "mediaRules", "allow", json!({ "hosts": ["x.example.com"] }));
    host.release_mod("fnmusic");
    {
        let shared = host.media_rules();
        let mut rules = shared.rules.lock().unwrap();
        assert!(!rules.allows("https://x.example.com/a", None, Some("media"), &Default::default()));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sandbox_session_permission_api_and_main_window_presence_are_upstream_shaped() {
    let root = temp_root("sandboxapi");
    let host = ProductionMainEntryHost::new(root.clone());
    let partition = "persist:folium.ytm.sandbox";
    assert_eq!(
        ok(&invoke(&host, "ytm", "net", "sessionRefusePermissions", json!({ "partition": partition }))),
        &Value::Null
    );
    assert_eq!(
        ok(&invoke(&host, "ytm", "net", "sessionUnrefusePermissions", json!({ "partition": partition }))),
        &Value::Null
    );
    assert_eq!(ok(&invoke(&host, "ytm", "windows", "mainWindowPresent", Value::Null)), &Value::Bool(true));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn net_fetch_validates_before_transport() {
    let root = temp_root("netval");
    let host = ProductionMainEntryHost::new(root.clone());
    // An ordinary mod without the permission is refused before any network happens.
    host.declare_mod("plain", vec![], false, vec![], vec![]);
    let refused = invoke(&host, "plain", "netFetch", "fetch", json!({ "url": "https://example.com/" }));
    assert_eq!(err(&refused), "permission-denied:net.fetch");
    // Bad scheme/method tags are upstream's exact ones.
    host.declare_mod("plain", vec![], false, vec![], vec!["net.fetch".to_owned()]);
    let scheme = invoke(&host, "plain", "netFetch", "fetch", json!({ "url": "ftp://example.com/x" }));
    assert_eq!(err(&scheme), "net-unsupported-protocol");
    let method = invoke(&host, "plain", "netFetch", "fetch", json!({ "url": "https://example.com/", "method": "BREW" }));
    assert_eq!(err(&method), "net-unsupported-method:BREW");
    let invalid = invoke(&host, "plain", "netFetch", "fetch", json!({ "url": "not a url" }));
    assert_eq!(err(&invalid), "net-invalid-url");
    let _ = std::fs::remove_dir_all(&root);
}

/// Live smoke: read-only GET against a public endpoint. Skips silently when the machine is offline —
/// the failure shapes are covered by the validation test regardless. No credentials anywhere.
#[test]
fn net_request_smoke_against_public_endpoint() {
    let root = temp_root("netsmoke");
    let host = ProductionMainEntryHost::new(root.clone());
    let envelope = invoke(
        &host,
        "m",
        "net",
        "request",
        json!({ "url": "https://example.com/", "method": "GET", "headers": {}, "timeoutMs": 10_000 }),
    );
    if envelope.get("ok") != Some(&Value::Bool(true)) {
        eprintln!("offline or filtered; skipping live smoke: {}", err(&envelope));
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    let result = ok(&envelope);
    assert_eq!(result.get("status").and_then(Value::as_u64), Some(200));
    use base64::Engine;
    let body = base64::engine::general_purpose::STANDARD
        .decode(result.get("bodyBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    let body = String::from_utf8_lossy(&body);
    assert!(body.contains("Example Domain"), "unexpected body: {}", &body[..body.len().min(120)]);
    // reqwest lowercases response header names, the shape mods consume upstream.
    assert!(result.pointer("/headers/content-type").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

/// Same smoke through the validated netFetch path, as a source mod with its wider allowances.
#[test]
fn net_fetch_smoke_as_source_mod() {
    let root = temp_root("fetchsmoke");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("fnmusic", vec![], true, vec![], vec![]);
    let envelope = invoke(
        &host,
        "fnmusic",
        "netFetch",
        "fetch",
        json!({ "url": "https://example.com/", "method": "GET", "headers": {} }),
    );
    if envelope.get("ok") != Some(&Value::Bool(true)) {
        eprintln!("offline or filtered; skipping live smoke: {}", err(&envelope));
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    assert_eq!(ok(&envelope).get("status").and_then(Value::as_u64), Some(200));
    let _ = std::fs::remove_dir_all(&root);
}

/// Streaming transport fixture: response metadata and the first body chunk cross
/// while the origin still holds the rest of the body open. A materializing host
/// cannot answer the initial fetch in this shape at all.
#[test]
fn net_fetch_streams_response_body_incrementally() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (first_sent, first_seen) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            assert_eq!(socket.read(&mut byte).unwrap(), 1);
            head.push(byte[0]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 6\r\ncontent-type: application/octet-stream\r\nconnection: close\r\n\r\nabc")
            .unwrap();
        socket.flush().unwrap();
        first_sent.send(()).unwrap();
        released.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        socket.write_all(b"def").unwrap();
        socket.flush().unwrap();
    });

    let root = temp_root("fetchstream");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("ytm", vec![], true, vec![], vec![]);
    let (answer_tx, answer_rx) = std::sync::mpsc::channel();
    let fetching_host = host.clone();
    std::thread::spawn(move || {
        answer_tx
            .send(invoke(
                &fetching_host,
                "ytm",
                "netFetch",
                "fetch",
                json!({ "url": format!("http://127.0.0.1:{port}/audio"), "method": "GET", "headers": {}, "stream": true }),
            ))
            .unwrap();
    });
    first_seen.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    let envelope = answer_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("fetch metadata must arrive before the body completes");
    let result = ok(&envelope);
    assert_eq!(result.get("status").and_then(Value::as_u64), Some(200), "{result}");
    assert_eq!(result.get("streaming").and_then(Value::as_bool), Some(true), "{result}");
    assert!(result.get("bodyBase64").is_none(), "streamed transport must not materialize bodyBase64: {result}");
    let stream_id = result.get("streamId").and_then(Value::as_u64).unwrap();

    let read_ready = |host: &ProductionMainEntryHost, stream_id: u64| {
        for _ in 0..200 {
            let answer = invoke(host, "ytm", "netFetch", "read", json!({ "streamId": stream_id }));
            let answer = ok(&answer);
            if answer.get("pending").and_then(Value::as_bool) == Some(true) {
                std::thread::sleep(std::time::Duration::from_millis(2));
                continue;
            }
            return answer.clone();
        }
        panic!("net stream stayed pending");
    };
    let first = read_ready(&host, stream_id);
    use base64::Engine;
    let first_bytes = base64::engine::general_purpose::STANDARD
        .decode(first.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(first_bytes, b"abc", "{first}");
    assert_ne!(first.get("done").and_then(Value::as_bool), Some(true), "{first}");

    release.send(()).unwrap();
    let second = read_ready(&host, stream_id);
    let second_bytes = base64::engine::general_purpose::STANDARD
        .decode(second.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(second_bytes, b"def", "{second}");
    let end = read_ready(&host, stream_id);
    assert_eq!(end.get("done").and_then(Value::as_bool), Some(true), "{end}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn playback_snapshot_and_export_spec_use_shell_hooks() {
    use std::sync::{Arc, RwLock};

    let root = temp_root("runtime-render");
    let host = ProductionMainEntryHost::new(root.clone());
    assert_eq!(ok(&invoke(&host, "m", "runtime", "playbackSnapshot", Value::Null)), &Value::Null);

    let snapshot = Arc::new(RwLock::new(json!({
        "song": null,
        "state": "paused",
        "position": 3.0,
        "duration": 20.0,
        "lines": [{"startTime": 1.0, "endTime": 4.0, "fullText": "line", "words": []}],
        "theme": null,
        "visualizerMode": "classic",
        "volume": 0.5,
        "muted": false,
        "loopMode": "off"
    })));
    let feed = snapshot.clone();
    host.set_playback_snapshot(Arc::new(move || feed.read().unwrap().clone()));
    let got = invoke(&host, "m", "runtime", "playbackSnapshot", Value::Null);
    assert_eq!(ok(&got)["position"], json!(3.0));

    let seen = Arc::new(RwLock::new(Value::Null));
    let seen_hook = seen.clone();
    host.set_export_video(Arc::new(move |spec, _snapshot| {
        *seen_hook.write().unwrap() = spec;
        json!({"ok":true,"outputPath":"out.webm"})
    }));
    let answer = invoke(&host, "m", "render", "exportVideo", json!({"spec":{"width":99999,"height":1,"fps":120,"startSec":2.0}}));
    assert_eq!(ok(&answer)["ok"], Value::Bool(true), "{answer}");
    let spec = seen.read().unwrap().clone();
    assert_eq!(spec["width"], json!(3840.0));
    assert_eq!(spec["height"], json!(180.0));
    assert_eq!(spec["fps"], json!(60.0));
    assert_eq!(spec["endSec"], json!(6.0));
    assert_eq!(spec["codec"], json!("vp9"));

    *snapshot.write().unwrap() = json!({"lines":[]});
    let refused = invoke(&host, "m", "render", "exportVideo", json!({"spec":{}}));
    assert_eq!(ok(&refused), &json!({"ok":false,"error":"export-no-lyrics"}));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn export_video_executes_end_to_end_through_ffmpeg_with_a_frame_source() {
    let root = temp_root("export-exec");
    let export_dir = root.join("exports");
    let host = ProductionMainEntryHost::new(root.clone());
    host.set_export_directory(export_dir.clone());
    host.set_playback_snapshot(std::sync::Arc::new(|| {
        json!({
            "lines": [{"startTime": 0.0, "endTime": 1.0, "fullText": "line", "words": []}],
            "songMeta": {"title": "Exec Song", "artist": "Exec Artist"}
        })
    }));
    // The shell's half of upstream's off-screen capture window: raw BGRA frames at the normalized size.
    let frames: folia_mods_runtime::export_ffmpeg::FrameSource = std::sync::Arc::new(|frame, _t| {
        let width = 320usize;
        let height = 180usize;
        let shade = (frame * 20) as u8;
        let mut bitmap = vec![0u8; width * height * 4];
        for pixel in 0..width * height {
            bitmap[pixel * 4] = shade;
            bitmap[pixel * 4 + 1] = shade;
            bitmap[pixel * 4 + 2] = shade;
            bitmap[pixel * 4 + 3] = 255;
        }
        Some(bitmap)
    });
    host.set_export_frame_source(frames);
    let answer = invoke(&host, "m", "render", "exportVideo", json!({"spec":{"width":320,"height":180,"fps":10,"codec":"prores"}}));
    let result = ok(&answer);
    if folia_mods_runtime::export_ffmpeg::resolve_ffmpeg(false).is_none() {
        // Machines without ffmpeg answer exactly as upstream: export-ffmpeg-not-found.
        assert_eq!(result.get("error").and_then(Value::as_str), Some("export-ffmpeg-not-found"), "{result}");
    } else {
        assert_eq!(result.get("ok").and_then(Value::as_bool), Some(true), "{result}");
        let output = result.get("outputPath").and_then(Value::as_str).unwrap_or_default().to_owned();
        assert!(output.ends_with(".mov"), "{output}");
        assert!(std::path::Path::new(&output).is_file(), "{output}");
        assert!(result.get("sizeBytes").and_then(Value::as_u64).unwrap_or(0) > 0);
    }
    // Without a frame source the answer names the missing half, not a generic failure.
    let host2 = ProductionMainEntryHost::new(root.clone());
    host2.set_export_directory(export_dir.clone());
    host2.set_playback_snapshot(std::sync::Arc::new(|| json!({"lines":[{"startTime":0.0,"endTime":1.0}]})));
    let no_renderer = invoke(&host2, "m", "render", "exportVideo", json!({"spec":{"codec":"prores"}}));
    assert_eq!(ok(&no_renderer).get("error").and_then(Value::as_str), Some("export-renderer-unavailable"), "{no_renderer}");
    let _ = std::fs::remove_dir_all(&root);
}
