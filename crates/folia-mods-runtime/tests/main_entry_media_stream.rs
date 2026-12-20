//! Media-serve streaming fixture: upstream mod handlers answer a web `Response`
//! whose body is usually a `ReadableStream` (ytm's `TrackBuffer.read`). The
//! host-side media dispatch must carry those bytes across the JSON boundary,
//! not only pre-materialized Buffers.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use base64::Engine;
use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

struct MediaHost;

impl MainEntryHost for MediaHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, _payload: &Value) -> String {
        match (service, action) {
            ("media", "serveRegistered") | ("media", "serveReleased") => ok_envelope(Value::Null),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn boot_stream_media_mod() -> ModRuntime {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-media-stream-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"mediastream\",\"name\":\"MediaStream\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"sources\":[{\"id\":\"mediastream\",\"name\":{\"en\":\"MediaStream\"},\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) { folium.sources.register({ id: 'mediastream', displayName: { en: 'MediaStream' }, capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'data:audio/wav;base64,AA==', quality: 'standard' }) } } }); }\n",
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
        // ytm's TrackBuffer shape: one allocated Buffer that download chunks are
        // set into, then ranged pieces are copied out through subarray. The second
        // piece is gated behind an rpc so the fixture can prove the host answered
        // metadata and first bytes before the body completed.
        const backing = Buffer.alloc(5);
        backing.set(new Uint8Array([1, 2, 3]), 0);
        backing.set(new Uint8Array([4, 5]), 3);
        const pieces = (async function* () {
            yield new Uint8Array(backing.subarray(0, 3));
            await new Promise((resolve) => { finishDownload = resolve; });
            yield new Uint8Array(backing.subarray(3, 5));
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
    config.main_host = Arc::new(MediaHost);
    let (runtime, report) = ModRuntime::start(validation.manifest.unwrap(), root, config).unwrap();
    assert!(report.main_executed, "main entry did not activate: {:?}", report.warnings);
    runtime
}

struct StreamingNetHost {
    state: std::sync::Mutex<(usize, bool)>,
}

impl StreamingNetHost {
    fn release(&self) {
        self.state.lock().unwrap().1 = true;
    }
}

impl MainEntryHost for StreamingNetHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, _payload: &Value) -> String {
        match (service, action) {
            ("media", "serveRegistered") | ("media", "serveReleased") => ok_envelope(Value::Null),
            ("netFetch", "fetch") => ok_envelope(json!({
                "status": 200,
                "statusText": "OK",
                "headers": { "content-type": "audio/webm" },
                "streaming": true,
                "streamId": 42,
            })),
            ("netFetch", "read") => {
                use base64::Engine;
                let mut state = self.state.lock().unwrap();
                if state.0 == 0 {
                    state.0 = 1;
                    ok_envelope(json!({ "chunkBase64": base64::engine::general_purpose::STANDARD.encode([1, 2, 3]), "done": false }))
                } else if state.0 == 1 && !state.1 {
                    ok_envelope(json!({ "pending": true }))
                } else if state.0 == 1 {
                    state.0 = 2;
                    ok_envelope(json!({ "chunkBase64": base64::engine::general_purpose::STANDARD.encode([4, 5]), "done": false }))
                } else {
                    ok_envelope(json!({ "done": true }))
                }
            }
            ("netFetch", "cancel") => ok_envelope(Value::Null),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn boot_netstream_media_mod(host: Arc<StreamingNetHost>) -> ModRuntime {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-media-netstream-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"medianetstream\",\"name\":\"MediaNetStream\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"sources\":[{\"id\":\"medianetstream\",\"name\":{\"en\":\"MediaNetStream\"},\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) { folium.sources.register({ id: 'medianetstream', displayName: { en: 'MediaNetStream' }, capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'data:audio/wav;base64,AA==', quality: 'standard' }) } } }); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("index.cjs"),
        r#"module.exports = function activate(api) {
    api.media.serve('audio', async () => api.net.fetch('https://media.example/track'));
};
"#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_host = host;
    let (runtime, report) = ModRuntime::start(validation.manifest.unwrap(), root, config).unwrap();
    assert!(report.main_executed, "main entry did not activate: {:?}", report.warnings);
    runtime
}

fn pull_until(runtime: &ModRuntime, stream_id: u64, terminal: bool) -> Value {
    for _ in 0..200 {
        let answer = runtime.pull_media_stream(stream_id, 64 * 1024).unwrap();
        if answer.get("pending").and_then(Value::as_bool) == Some(true) {
            std::thread::sleep(std::time::Duration::from_millis(2));
            continue;
        }
        if terminal || answer.get("chunkBase64").and_then(Value::as_str).is_some() {
            return answer;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("media stream pull did not produce the awaited result");
}

#[test]
fn media_serve_streams_readable_stream_response_bodies_incrementally() {
    let runtime = boot_stream_media_mod();
    let answer = runtime.serve_media("audio", json!({"path": "song/high", "query": {}})).unwrap();
    assert_eq!(answer.get("status").and_then(Value::as_u64), Some(206), "{answer}");
    assert_eq!(answer.pointer("/headers/content-range").and_then(Value::as_str), Some("bytes 0-4/5"), "{answer}");
    assert_eq!(answer.get("streamed").and_then(Value::as_bool), Some(true), "{answer}");
    assert!(answer.get("bodyBase64").is_none(), "the body must not be materialized into the metadata answer: {answer}");
    let stream_id = answer.get("streamId").and_then(Value::as_u64).unwrap();

    // The first bytes cross while the mod's download is still open: EOF is gated
    // behind the finish rpc below. This is the Electron protocol-handler behavior
    // the loopback bridge needs.
    let first = pull_until(&runtime, stream_id, false);
    let first_bytes = base64::engine::general_purpose::STANDARD
        .decode(first.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(first_bytes, vec![1, 2, 3], "{first}");
    assert_ne!(first.get("done").and_then(Value::as_bool), Some(true), "{first}");

    runtime.invoke_main_rpc("finish", vec![]).unwrap();
    let second = pull_until(&runtime, stream_id, false);
    let second_bytes = base64::engine::general_purpose::STANDARD
        .decode(second.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(second_bytes, vec![4, 5], "{second}");
    let end = pull_until(&runtime, stream_id, true);
    assert_eq!(end.get("done").and_then(Value::as_bool), Some(true), "{end}");

    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn media_serve_consumes_streaming_net_fetch_without_runtime_head_of_line_blocking() {
    let host = Arc::new(StreamingNetHost { state: std::sync::Mutex::new((0, false)) });
    let runtime = boot_netstream_media_mod(host.clone());
    let answer = runtime.serve_media("audio", json!({"path": "song/high", "query": {}})).unwrap();
    assert_eq!(answer.get("streamed").and_then(Value::as_bool), Some(true), "{answer}");
    let stream_id = answer.get("streamId").and_then(Value::as_u64).unwrap();
    // The inner network stream is open but its second chunk is withheld. The first media bytes must
    // still cross the media boundary, proving pending network reads do not park the QuickJS worker.
    let first = pull_until(&runtime, stream_id, false);
    let first_bytes = base64::engine::general_purpose::STANDARD
        .decode(first.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(first_bytes, vec![1, 2, 3], "{first}");

    host.release();
    let second = pull_until(&runtime, stream_id, false);
    let second_bytes = base64::engine::general_purpose::STANDARD
        .decode(second.get("chunkBase64").and_then(Value::as_str).unwrap_or_default())
        .unwrap();
    assert_eq!(second_bytes, vec![4, 5], "{second}");
    let end = pull_until(&runtime, stream_id, true);
    assert_eq!(end.get("done").and_then(Value::as_bool), Some(true), "{end}");

    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
}
