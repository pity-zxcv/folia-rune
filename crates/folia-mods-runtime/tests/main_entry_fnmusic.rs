//! End-to-end fixture: the canonical fnmusic built-in source boots its main entry in the QuickJS runtime
//! and issues api calls — rpc, legacy store, seal, media serve/url — against a credential-free scripted
//! transport standing in for the fnOS NAS. The bridge file is upstream verbatim; the entry is its compiled
//! shape. No credentials and no network: the transport is injected.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;
use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope, sha256_hex};
use folia_mods_runtime::main_host::ModDataStore;
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

fn b64encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn b64decode(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default()
}

#[derive(Clone, Debug)]
struct RecordedRequest {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

struct FixtureMainHost {
    store: ModDataStore,
    legacy: Mutex<std::collections::BTreeMap<String, Value>>,
    served: Mutex<Vec<String>>,
    released: Mutex<Vec<String>>,
    requests: Mutex<Vec<RecordedRequest>>,
    logs: Mutex<Vec<String>>,
}

fn temp_dir(tag: &str) -> PathBuf {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("folia-fnmusic-e2e-{tag}-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The scripted fnOS NAS: password-login/logout envelopes, the track stream, and covers. Credential-free —
/// the fixture account exists only in this table.
fn scripted_response(request: &RecordedRequest) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
    let url = url::Url::parse(&request.url).map_err(|error| error.to_string())?;
    let path = url.path().to_owned();
    let envelope = |data: Value| serde_json::to_vec(&json!({"code": 0, "msg": "", "data": data})).unwrap();
    match (request.method.as_str(), path.as_str()) {
        ("POST", "/music/api/v1/user/password-login") => {
            let body: Value = serde_json::from_str(request.body.as_deref().unwrap_or("{}")).unwrap_or(Value::Null);
            if body.get("password").and_then(Value::as_str) == Some(&sha256_hex(b"pw")) {
                Ok((200, vec![("content-type".to_owned(), "application/json".to_owned())], envelope(json!({
                    "userToken": "tok-abc",
                    "user": { "guid": "u-1", "name": "Tester" },
                }))))
            } else {
                Ok((200, vec![("content-type".to_owned(), "application/json".to_owned())], serde_json::to_vec(&json!({
                    "code": 120001, "msg": "账号或密码错误",
                })).unwrap()))
            }
        }
        ("POST", "/music/api/v1/user/logout") => Ok((200, vec![], envelope(Value::Null))),
        ("GET", "/music/api/v1/track/stream") => Ok((
            200,
            vec![
                ("content-type".to_owned(), "audio/x-flac".to_owned()),
                ("content-length".to_owned(), "10".to_owned()),
                ("accept-ranges".to_owned(), "bytes".to_owned()),
            ],
            b"FAKE-AUDIO".to_vec(),
        )),
        ("GET", "/music/api/v1/static/cover") => Ok((200, vec![("content-type".to_owned(), "image/jpeg".to_owned())], b"FAKE-COVER!".to_vec())),
        _ => Ok((404, vec![], serde_json::to_vec(&json!({"code": 404, "msg": "not found"})).unwrap())),
    }
}

impl FixtureMainHost {
    fn answer_transport(&self, payload: &Value) -> String {
        let headers: Vec<(String, String)> = payload
            .get("headers")
            .and_then(Value::as_object)
            .map(|map| map.iter().map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_owned())).collect())
            .unwrap_or_default();
        let request = RecordedRequest {
            url: payload.get("url").and_then(Value::as_str).unwrap_or_default().to_owned(),
            method: payload.get("method").and_then(Value::as_str).unwrap_or("GET").to_owned(),
            headers,
            body: payload.get("bodyBase64").and_then(Value::as_str).map(b64decode).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .or_else(|| payload.get("body").and_then(Value::as_str).map(str::to_owned)),
        };
        self.requests.lock().unwrap().push(request.clone());
        match scripted_response(&request) {
            Ok((status, headers, body)) => {
                let mut map = serde_json::Map::new();
                for (key, value) in headers {
                    map.insert(key, Value::String(value));
                }
                ok_envelope(json!({
                    "status": status,
                    "statusText": "",
                    "headers": Value::Object(map),
                    "bodyBase64": b64encode(&body),
                }))
            }
            Err(message) => err_envelope(message),
        }
    }
}

impl MainEntryHost for FixtureMainHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        match (service, action) {
            ("storage", "get") => match self.store.get(payload.get("key").and_then(Value::as_str).unwrap_or("")) {
                Ok(value) => ok_envelope(value.unwrap_or(Value::Null)),
                Err(error) => err_envelope(error),
            },
            ("storage", "set") => match self.store.set(
                payload.get("key").and_then(Value::as_str).unwrap_or(""),
                payload.get("value"),
            ) {
                Ok(()) => ok_envelope(Value::Null),
                Err(error) => err_envelope(error),
            },
            ("storage", "has") => ok_envelope(json!(self.store.has(payload.get("key").and_then(Value::as_str).unwrap_or("")).unwrap_or(false))),
            ("storage", "delete") => {
                let _ = self.store.delete(payload.get("key").and_then(Value::as_str).unwrap_or(""));
                ok_envelope(Value::Null)
            }
            ("storage", "keys") => ok_envelope(json!(self.store.keys())),
            ("storage", "path") => ok_envelope(json!("/fixture-storage")),
            ("secrets", "get") | ("secrets", "has") | ("secrets", "set") => err_envelope("secrets unused in this fixture"),
            ("legacy", action) => {
                let key = payload.get("key").and_then(Value::as_str).unwrap_or("").to_owned();
                let mut legacy = self.legacy.lock().unwrap();
                match action {
                    "get" => ok_envelope(legacy.get(&key).cloned().unwrap_or(Value::Null)),
                    "set" => {
                        match payload.get("value") {
                            Some(Value::Null) | None => {
                                legacy.remove(&key);
                            }
                            Some(value) => {
                                legacy.insert(key, value.clone());
                            }
                        }
                        ok_envelope(Value::Null)
                    }
                    "has" => ok_envelope(json!(legacy.contains_key(&key))),
                    "delete" => {
                        legacy.remove(&key);
                        ok_envelope(Value::Null)
                    }
                    _ => err_envelope(format!("legacy.{action} unknown")),
                }
            }
            // The fake credential store: reversible, clearly not plaintext (a test double for DPAPI).
            ("seal", "available") => ok_envelope(json!(true)),
            ("seal", "seal") => {
                let text = payload.get("text").and_then(Value::as_str).unwrap_or_default();
                let reversed: Vec<u8> = text.bytes().rev().collect();
                ok_envelope(json!(b64encode(&reversed)))
            }
            ("seal", "open") => {
                let sealed = payload.get("sealed").and_then(Value::as_str).unwrap_or_default();
                let bytes = b64decode(sealed);
                let reversed: Vec<u8> = bytes.iter().rev().copied().collect();
                match String::from_utf8(reversed) {
                    Ok(text) => ok_envelope(json!(text)),
                    Err(error) => err_envelope(error.to_string()),
                }
            }
            ("net", "request") => self.answer_transport(payload),
            ("netFetch", "fetch") => self.answer_transport(payload),
            ("net", "resolveProxy") => ok_envelope(json!("DIRECT")),
            ("log", level) => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default();
                self.logs.lock().unwrap().push(format!("{level}:{message}"));
                ok_envelope(Value::Null)
            }
            ("media", "serveRegistered") => {
                self.served.lock().unwrap().push(payload.get("name").and_then(Value::as_str).unwrap_or_default().to_owned());
                ok_envelope(Value::Null)
            }
            ("media", "serveReleased") => {
                self.released.lock().unwrap().push(payload.get("name").and_then(Value::as_str).unwrap_or_default().to_owned());
                ok_envelope(Value::Null)
            }
            ("mediaRules", "allow") => ok_envelope(json!({"id": 1})),
            ("mediaRules", _) => ok_envelope(Value::Null),
            ("host", "locale") => ok_envelope(json!("zh-CN")),
            ("windows", "mainWindowPresent") => ok_envelope(json!(true)),
            ("runtime", "playbackSnapshot") => ok_envelope(Value::Null),
            ("diagnostics", _) => ok_envelope(Value::Null),
            ("errors", "report") => ok_envelope(Value::Null),
            ("cache", "dir") => ok_envelope(json!("/fixture-cache")),
            ("cache", _) => err_envelope("cache unused in this fixture"),
            _ => err_envelope(format!("{service}.{action} is unavailable in this host")),
        }
    }
}

fn boot() -> (ModRuntime, folia_mods_runtime::ActivationReport, Arc<FixtureMainHost>, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/fnmusic");
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let manifest = validation.manifest.unwrap();
    let dir = temp_dir("boot");
    let host = Arc::new(FixtureMainHost {
        store: ModDataStore::ordinary(dir.clone()),
        legacy: Mutex::new(std::collections::BTreeMap::new()),
        served: Mutex::new(Vec::new()),
        released: Mutex::new(Vec::new()),
        requests: Mutex::new(Vec::new()),
        logs: Mutex::new(Vec::new()),
    });
    let registries = RuntimeRegistries::default();
    let mut config = RuntimeConfig::new(Arc::new(NullHost), registries);
    config.main_host = host.clone();
    config.legacy_store_keys = vec!["fnmusic-config".to_owned(), "fnmusic-device-id".to_owned()];
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    (runtime, report, host, dir)
}

#[test]
fn fnmusic_main_entry_boots_and_issues_api_calls() {
    let (runtime, report, host, dir) = boot();
    assert!(report.main_executed, "the main entry ran: {report:?}");
    assert!(report.warnings.is_empty(), "activation warnings: {:?}", report.warnings);
    // Activation registered both media routes upstream's modProtocol serves.
    assert_eq!(host.served.lock().unwrap().as_slice(), &["stream".to_owned(), "cover".to_owned()]);

    // getStatus before sign-in: unconfigured.
    let status = runtime.invoke_main_rpc("request", vec![json!("getStatus"), json!({})]).unwrap();
    assert_eq!(status.get("ok").and_then(Value::as_bool), Some(true), "{status}");
    assert_eq!(status.pointer("/data/configured").and_then(Value::as_bool), Some(false), "{status}");

    // login against the scripted NAS: the bridge SHA-256s the password, picks the direct LAN base, and
    // persists the session sealed into the claimed legacy keys.
    let login = runtime
        .invoke_main_rpc("request", vec![json!("login"), json!({"base": "mynas.local:5666", "username": "u", "password": "pw"})])
        .unwrap();
    assert_eq!(login.get("ok").and_then(Value::as_bool), Some(true), "login failed: {login}");
    let requests = host.requests.lock().unwrap();
    let login_request = requests.iter().find(|request| request.url.contains("password-login")).expect("a login request hit the transport");
    assert_eq!(login_request.method, "POST");
    let login_body: Value = serde_json::from_str(login_request.body.as_deref().unwrap_or("{}")).unwrap();
    assert_eq!(login_body.get("password").and_then(Value::as_str).map(str::to_owned), Some(sha256_hex(b"pw")), "sha256 of the password");
    assert!(login_body.get("deviceId").and_then(Value::as_str).is_some_and(|id| id.len() == 32), "a device id was minted: {login_body}");
    assert!(login_request.url.starts_with("http://mynas.local:5666/music/api/v1/user/password-login"), "{}", login_request.url);
    drop(requests);

    // The session is in the legacy store under the claimed keys, and only ciphertext is there.
    let legacy = host.legacy.lock().unwrap();
    let sealed_config = legacy.get("fnmusic-config").and_then(Value::as_str).expect("config persisted");
    assert!(!sealed_config.contains("tok-abc"), "plaintext token must never sit in the store: {sealed_config}");
    assert!(legacy.contains_key("fnmusic-device-id"), "the device id is kept across logins");
    drop(legacy);

    // getStatus after sign-in.
    let status = runtime.invoke_main_rpc("request", vec![json!("getStatus"), json!({})]).unwrap();
    assert_eq!(status.pointer("/data/authenticated").and_then(Value::as_bool), Some(true), "{status}");
    assert_eq!(status.pointer("/data/base").and_then(Value::as_str), Some("http://mynas.local:5666"), "{status}");

    // stream: the media route URL the renderer plays, with no credentials in it.
    let stream = runtime.invoke_main_rpc("request", vec![json!("stream"), json!({"trackId": "t-1"})]).unwrap();
    let url = stream.pointer("/data/url").and_then(Value::as_str).unwrap_or_default();
    assert_eq!(url, "folia-mod://fnmusic/_media/stream?guid=t-1", "{stream}");
    assert!(!url.contains("tok-abc"));

    // The media serve route forwards upstream with the auth cookie and answers the audio bytes.
    let answer = runtime.serve_media("stream", json!({"query": {"guid": "t-1"}})).unwrap();
    assert_eq!(answer.get("status").and_then(Value::as_u64), Some(200), "{answer}");
    let body = b64decode(answer.get("bodyBase64").and_then(Value::as_str).unwrap_or_default());
    assert_eq!(body, b"FAKE-AUDIO");
    let requests = host.requests.lock().unwrap();
    let upstream = requests.iter().find(|request| request.url.contains("track/stream")).expect("the read was forwarded upstream");
    let cookie = upstream.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("cookie")).map(|(_, value)| value.clone());
    assert_eq!(cookie.as_deref(), Some("music-token=tok-abc"), "the auth cookie rides the forward: {upstream:?}");
    drop(requests);

    // coverUrl + cover serve.
    let cover = runtime.invoke_main_rpc("request", vec![json!("coverUrl"), json!({"coverId": "c-9", "size": 300})]).unwrap();
    assert_eq!(
        cover.pointer("/data/url").and_then(Value::as_str),
        Some("folia-mod://fnmusic/_media/cover?coverId=c-9&size=300"),
        "{cover}",
    );
    let answer = runtime.serve_media("cover", json!({"query": {"coverId": "c-9"}})).unwrap();
    assert_eq!(answer.get("status").and_then(Value::as_u64), Some(200), "{answer}");

    // logout clears the config but keeps the device id, upstream's sign-out shape.
    let logout = runtime.invoke_main_rpc("request", vec![json!("logout"), json!({})]).unwrap();
    assert_eq!(logout.get("ok").and_then(Value::as_bool), Some(true), "{logout}");
    let legacy = host.legacy.lock().unwrap();
    assert!(!legacy.contains_key("fnmusic-config"), "the sign-in is cleared");
    assert!(legacy.contains_key("fnmusic-device-id"), "the device id survives logout");
    drop(legacy);

    // Unload releases the media routes (api.media.serve's keep()), upstream's release-on-unload ordering.
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let released = host.released.lock().unwrap();
    assert!(released.contains(&"stream".to_owned()) && released.contains(&"cover".to_owned()), "released: {released:?}");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fnmusic_login_failure_shape_matches_upstream() {
    let (runtime, report, host, dir) = boot();
    assert!(report.main_executed);
    // A wrong password answers the business-error envelope code (120001), not a network error.
    let login = runtime
        .invoke_main_rpc("request", vec![json!("login"), json!({"base": "mynas.local:5666", "username": "u", "password": "wrong"})])
        .unwrap();
    assert_eq!(login.get("ok").and_then(Value::as_bool), Some(false), "{login}");
    assert_eq!(login.pointer("/error/code").and_then(Value::as_u64), Some(120001), "{login}");
    // Nothing was persisted.
    assert!(host.legacy.lock().unwrap().get("fnmusic-config").is_none());
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
