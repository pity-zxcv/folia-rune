// Credential-free replay fixtures for the Folium main-entry host API surface. Every case replicates a
// behavior pinned by upstream tests (`test/unit/mod-system/modApi.test.ts`, `folium2Files.test.ts`) or
// directly by the upstream implementation's branching (`electron/modSystem/sourceApi.cjs`,
// `modProtocol.cjs`, `modApi.cjs`).

use std::collections::BTreeMap;

use folia_mods_runtime::main_host::*;
use serde_json::{Value, json};

/* --- parseRangeHeader vectors, verbatim from folium2Files.test.ts --- */

#[test]
fn range_header_matches_upstream_vectors() {
    assert_eq!(parse_range_header(Some("bytes=0-"), 10), RangeResolution::Satisfiable { start: 0, end: 9 });
    assert_eq!(parse_range_header(Some("bytes=-3"), 10), RangeResolution::Satisfiable { start: 7, end: 9 });
    assert_eq!(parse_range_header(Some("bytes=4-100"), 10), RangeResolution::Satisfiable { start: 4, end: 9 });
    assert_eq!(parse_range_header(Some("bytes=10-"), 10), RangeResolution::Unsatisfiable);
    assert_eq!(parse_range_header(None, 10), RangeResolution::None);
    assert_eq!(parse_range_header(Some("bytes=1-2,4-5"), 10), RangeResolution::None);
    // Directly branched upstream behavior the test file does not pin:
    assert_eq!(parse_range_header(Some("bytes="), 10), RangeResolution::None); // both groups empty
    assert_eq!(parse_range_header(Some("bytes=2-4"), 10), RangeResolution::Satisfiable { start: 2, end: 4 });
    assert_eq!(parse_range_header(Some("  bytes=2-4  "), 10), RangeResolution::Satisfiable { start: 2, end: 4 }); // trimmed
    assert_eq!(parse_range_header(Some("bytes=-0"), 10), RangeResolution::Unsatisfiable); // size - 0 → start 10 ≥ size
    assert_eq!(parse_range_header(Some("bytes=-20"), 10), RangeResolution::Satisfiable { start: 0, end: 9 }); // clamped
    assert_eq!(parse_range_header(Some("bytes=9-"), 10), RangeResolution::Satisfiable { start: 9, end: 9 });
    assert_eq!(parse_range_header(Some("bytes=0-"), 0), RangeResolution::Unsatisfiable); // empty file
    assert_eq!(parse_range_header(Some("items=0-"), 10), RangeResolution::None); // wrong unit
    assert_eq!(parse_range_header(Some("bytes=4-2"), 10), RangeResolution::Unsatisfiable); // start > end
    assert_eq!(parse_range_header(Some("bytes=1-2-3"), 10), RangeResolution::None); // extra dash breaks the regex
}

/* --- decodePathSegment / the 400 rule --- */

#[test]
fn path_segments_match_upstream_400_rule() {
    // Verbatim sneaky inputs from folium2Files.test.ts.
    for sneaky in ["x%2F..%2F..%2Fconfig.json", "..%2Fconfig.json", "a%5C..%5Cb"] {
        let decoded = decode_path_segment(sneaky);
        assert!(decoded.as_deref().is_none_or(segment_is_invalid), "{sneaky} must decode to an invalid segment");
    }
    assert_eq!(decode_path_segment("plain"), Some("plain".to_owned()));
    assert_eq!(decode_path_segment("%41%42"), Some("AB".to_owned()));
    assert_eq!(decode_path_segment("%"), None); // malformed triplet
    assert_eq!(decode_path_segment("%zz"), None);
    assert_eq!(decode_path_segment("%ff"), None); // invalid UTF-8 after decoding, decodeURIComponent throws
    assert!(segment_is_invalid(".."));
    assert!(segment_is_invalid("."));
    assert!(segment_is_invalid("a/b"));
    assert!(segment_is_invalid("a\\b"));
    assert!(!segment_is_invalid("config.json"));
    // Legacy media scheme reduction: host is the first segment, empty steps drop out.
    assert_eq!(
        legacy_media_segments("cover", "/"),
        vec![Some("cover".to_owned())],
    );
    assert_eq!(legacy_media_segments("", "/cover"), vec![Some("cover".to_owned())]);
    assert!(segments_invalid(&legacy_media_segments("", "/cover/..%2F..%2Fx")));
}

/* --- media.serve registry and media.url --- */

#[test]
fn media_serve_registry_matches_upstream() {
    let mut registry = MediaServeRegistry::default();
    assert!(media_serve_name_error("audio").is_none());
    assert_eq!(
        media_serve_name_error("Bad Name"),
        Some("media.serve requires a name matching /^[a-z0-9][a-z0-9-]{0,63}$/"),
    );
    assert!(media_serve_name_error("-lead").is_some());
    assert!(media_serve_name_error("").is_some());
    assert!(media_serve_name_error(&"a".repeat(65)).is_some());
    assert!(media_serve_name_error(&"a".repeat(64)).is_none());

    let token = registry.serve("audio").unwrap();
    assert!(registry.is_served("audio"));
    let duplicate = registry.serve("audio").unwrap_err();
    assert_eq!(duplicate, "media.serve: \"audio\" is already served");
    registry.release(&token);
    assert!(!registry.is_served("audio"));
    // After release the name may be served again (a re-activated mod).
    let again = registry.serve("audio").unwrap();
    registry.release_all();
    assert!(!registry.is_served("audio"));
    drop(again);
}

#[test]
fn media_url_matches_upstream_building() {
    assert_eq!(media_url("fnmusic", "cover", ""), "folia-mod://fnmusic/_media/cover");
    assert_eq!(media_url("fnmusic", "cover", "x/y"), "folia-mod://fnmusic/_media/cover/x/y");
    // Leading slashes are stripped from rest.
    assert_eq!(media_url("fnmusic", "cover", "//x"), "folia-mod://fnmusic/_media/cover/x");
    // encodeURIComponent of the name.
    assert_eq!(media_url("m", "a b", ""), "folia-mod://m/_media/a%20b");
}

/* --- partitions --- */

#[test]
fn partitions_match_upstream_naming() {
    assert_eq!(own_partition_of("apple-music", "login"), "persist:folium.apple-music.login");
    // A claimed partition passes through verbatim.
    let claimed = |name: &str| name == "folia-ytm";
    assert_eq!(resolve_partition("ytm", "folia-ytm", &claimed).unwrap(), "folia-ytm");
    // Own names become the mod's partition.
    assert_eq!(resolve_partition("ytm", "sandbox", &claimed).unwrap(), "persist:folium.ytm.sandbox");
    // Bad names throw with upstream's exact text.
    assert_eq!(
        resolve_partition("ytm", "Bad Name", &claimed).unwrap_err(),
        "net.session requires a partition name matching /^[a-z0-9][a-z0-9-]{0,63}$/ or a claimed one",
    );
    assert!(resolve_partition("ytm", "", &claimed).is_err());
}

/* --- legacy store --- */

#[derive(Default)]
struct MemoryBackend {
    values: BTreeMap<String, Value>,
}

impl LegacyStoreBackend for MemoryBackend {
    fn get(&self, key: &str) -> Value {
        self.values.get(key).cloned().unwrap_or(Value::Null)
    }
    fn set(&mut self, key: &str, value: Value) {
        self.values.insert(key.to_owned(), value);
    }
    fn has(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }
    fn delete(&mut self, key: &str) {
        self.values.remove(key);
    }
}

#[test]
fn legacy_store_enforces_claims_and_release() {
    let store_keys = vec!["BODIAN_SESSION_V2".to_owned(), "BODIAN_DEVICE_ID".to_owned()];
    let mut store = LegacyStore::new(store_keys, MemoryBackend::default());
    // An unclaimed key throws for every operation.
    assert_eq!(store.get("OTHER").unwrap_err(), "legacy-key-not-claimed:OTHER");
    assert_eq!(store.set("OTHER", json!(1)).unwrap_err(), "legacy-key-not-claimed:OTHER");
    assert_eq!(store.delete("OTHER").unwrap_err(), "legacy-key-not-claimed:OTHER");
    assert!(store.has("OTHER").is_err());
    // Claimed keys round-trip.
    store.set("BODIAN_SESSION_V2", json!({"uid": "1"})).unwrap();
    assert!(store.has("BODIAN_SESSION_V2").unwrap());
    assert_eq!(store.get("BODIAN_SESSION_V2").unwrap(), json!({"uid": "1"}));
    // Once released, writes and deletes silently do nothing; reads still answer.
    store.release();
    store.set("BODIAN_SESSION_V2", json!({"uid": "2"})).unwrap();
    store.delete("BODIAN_SESSION_V2").unwrap();
    assert_eq!(store.get("BODIAN_SESSION_V2").unwrap(), json!({"uid": "1"}), "stale sign-in must not be written back after release");
}

/* --- seal --- */

struct FakeCrypto {
    available: bool,
}

impl SealCrypto for FakeCrypto {
    fn encryption_available(&self) -> bool {
        self.available
    }
    fn encrypt_string(&self, plain: &str) -> Result<Vec<u8>, String> {
        // Test double standing in for DPAPI/keychain: reversible, clearly not plaintext.
        Ok(plain.bytes().rev().collect())
    }
    fn decrypt_string(&self, sealed: &[u8]) -> Result<String, String> {
        let reversed: Vec<u8> = sealed.iter().rev().copied().collect();
        String::from_utf8(reversed).map_err(|error| error.to_string())
    }
}

#[test]
fn seal_matches_upstream_gate() {
    let seal = SealService::new(FakeCrypto { available: true });
    assert!(seal.available());
    let sealed = seal.seal("secret-token").unwrap();
    assert_eq!(seal.open(&sealed).unwrap(), "secret-token");

    let unavailable = SealService::new(FakeCrypto { available: false });
    assert!(!unavailable.available()); // available() never throws
    assert!(unavailable.seal("x").is_err());
    assert!(unavailable.open("eA==").is_err());
}

/* --- rpc --- */

#[test]
fn rpc_names_and_payloads_match_upstream() {
    assert!(rpc_name_valid("ping"));
    assert!(rpc_name_valid("status.changed"));
    assert!(rpc_name_valid("a-b_c.d"));
    assert!(!rpc_name_valid("bad name"));
    assert!(!rpc_name_valid(""));
    assert!(!rpc_name_valid("-lead"));
    assert_eq!(rpc_send_name_error("bad name"), Some("rpc.send requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/"));
    assert_eq!(rpc_handle_name_error("bad name"), Some("rpc.handle requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/"));

    // Verbatim serialization cases from modApi.test.ts.
    assert_eq!(serialize_rpc_payload(Some(&json!({"playing": true, "title": "歌"}))).unwrap(), r#"{"playing":true,"title":"歌"}"#);
    assert_eq!(serialize_rpc_payload(None).unwrap(), "null");
    assert_eq!(serialize_rpc_payload(Some(&json!(0))).unwrap(), "0");
}

#[test]
fn rpc_payload_cap_counts_utf8_bytes() {
    assert_eq!(RPC_SEND_MAX_BYTES, 64 * 1024);
    // A JSON string is its characters plus two quotes: cap-2 fits, cap-1 does not.
    let fits = json!("a".repeat(RPC_SEND_MAX_BYTES - 2));
    assert!(serialize_rpc_payload(Some(&fits)).is_ok());
    let over = json!("a".repeat(RPC_SEND_MAX_BYTES - 1));
    assert_eq!(serialize_rpc_payload(Some(&over)).unwrap_err(), format!("rpc-payload-too-large:{RPC_SEND_MAX_BYTES}"));
    // Three bytes each in UTF-8: fewer characters than the cap, more bytes.
    let wide = json!("歌".repeat(RPC_SEND_MAX_BYTES / 3));
    assert!(serialize_rpc_payload(Some(&wide)).is_err());
}

#[test]
fn rpc_registry_rejects_duplicates() {
    let mut registry = RpcRegistry::default();
    registry.register("request").unwrap();
    assert_eq!(registry.register("request").unwrap_err(), "duplicate rpc handler \"request\"");
    registry.clear();
    registry.register("request").unwrap();
}

/* --- permission gate --- */

#[test]
fn permission_gate_matches_upstream() {
    let declared = vec!["playback.read".to_owned()];
    assert_eq!(require_permission(&[], false, PLAYBACK_PERMISSION).unwrap_err(), "permission-denied:playback.read");
    assert!(require_permission(&declared, false, PLAYBACK_PERMISSION).is_ok());
    assert_eq!(require_permission(&[], false, STORAGE_PERMISSION).unwrap_err(), "permission-denied:filesystem.data");
    assert_eq!(require_permission(&[], false, EXPORT_PERMISSION).unwrap_err(), "permission-denied:render.export");
    // Folium 2.0: a source mod's storage needs no filesystem.data; every other gate stays.
    assert!(require_permission(&[], true, STORAGE_PERMISSION).is_ok());
    assert!(require_permission(&[], true, PLAYBACK_PERMISSION).is_err());
    // A declared permission is still honored for ordinary mods.
    assert!(require_permission(&["filesystem.data".to_owned()], false, STORAGE_PERMISSION).is_ok());
}

/* --- mod data store --- */

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("folia-main-host-{tag}-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn data_store_roundtrip_and_prototype_keys() {
    let dir = temp_dir("roundtrip");
    let store = ModDataStore::ordinary(dir.clone());
    store.set("answer", Some(&json!(42))).unwrap();
    assert_eq!(store.get("answer").unwrap(), Some(json!(42)));
    assert!(store.has("answer").unwrap());
    assert_eq!(store.keys(), vec!["answer"]);
    store.delete("answer").unwrap();
    assert!(!store.has("answer").unwrap());

    // Prototype names are ordinary keys (upstream: prototype-free object).
    assert!(!store.has("constructor").unwrap());
    assert_eq!(store.get("toString").unwrap(), None);
    store.set("__proto__", Some(&json!({"a": 1}))).unwrap();
    assert!(store.has("__proto__").unwrap());
    assert_eq!(store.get("__proto__").unwrap(), Some(json!({"a": 1})));
    assert_eq!(store.keys(), vec!["__proto__"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn data_store_key_and_value_validation() {
    let dir = temp_dir("validation");
    let store = ModDataStore::ordinary(dir.clone());
    assert_eq!(store.get("").unwrap_err(), "storage key must be a non-empty string");
    assert_eq!(
        store.set("k", None).unwrap_err(),
        "storage value must be JSON-serializable (use delete to remove a key)",
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn data_store_quota_keeps_previous_data() {
    let dir = temp_dir("quota");
    let store = ModDataStore::new(dir.clone(), 64);
    store.set("small", Some(&json!(1))).unwrap();
    let error = store.set("big", Some(&json!("x".repeat(200)))).unwrap_err();
    assert!(error.starts_with("storage-quota-exceeded"), "{error}");
    assert_eq!(store.get("small").unwrap(), Some(json!(1)));
    assert!(!store.has("big").unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn data_store_serializes_across_instances() {
    let dir = temp_dir("instances");
    let first = ModDataStore::ordinary(dir.clone());
    let second = ModDataStore::ordinary(dir.clone());
    for index in 0..20 {
        let store = if index % 2 == 0 { &first } else { &second };
        store.set(&format!("k{index}"), Some(&json!(index))).unwrap();
    }
    assert_eq!(first.keys().len(), 20);
    // The file shape upstream writes: indented JSON in mod-data.json.
    let text = std::fs::read_to_string(dir.join(DATA_FILE_NAME)).unwrap();
    assert!(text.contains("\n  \""), "pretty-printed with two-space indent: {text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn data_store_load_failures_are_empty_objects() {
    let dir = temp_dir("corrupt");
    // Corrupt JSON.
    std::fs::write(dir.join(DATA_FILE_NAME), "not json").unwrap();
    let store = ModDataStore::ordinary(dir.clone());
    assert_eq!(store.keys(), Vec::<String>::new());
    // A valid JSON array is not an object: empty.
    std::fs::write(dir.join(DATA_FILE_NAME), "[1,2]").unwrap();
    assert_eq!(store.keys(), Vec::<String>::new());
    assert_eq!(store.get("anything").unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

/* --- native grants --- */

#[test]
fn native_grants_match_upstream_errors() {
    let manifest = vec!["librespot".to_owned()];
    assert_eq!(native_grant(&manifest, "librespot", true, false), Ok(NativeGrant::Shipped));
    assert_eq!(native_grant(&manifest, "librespot", false, true), Ok(NativeGrant::OwnInMod));
    assert_eq!(native_grant(&manifest, "librespot", false, false).unwrap_err(), "native-not-granted:librespot");
    assert_eq!(native_grant(&[], "librespot", true, true).unwrap_err(), "native-not-granted:librespot");
    assert_eq!(native_not_in_mod_error("librespot", "win32", "x64"), "native-not-in-mod:librespot:win32-x64");
}

/* --- shell.openExternal --- */

#[test]
fn web_url_gate_matches_upstream() {
    assert!(require_web_url("https://example.com").is_ok());
    assert!(require_web_url("http://localhost:3000").is_ok());
    assert_eq!(
        require_web_url("file:///etc/passwd").unwrap_err(),
        "shell.openExternal requires an http(s) URL",
    );
    assert!(require_web_url("javascript:alert(1)").is_err());
    assert!(require_web_url("not a url").is_err());
}

/* --- media answer outcomes --- */

#[test]
fn media_outcomes_match_upstream_shaping() {
    assert_eq!(media_answer_outcome(MediaAnswer::Nothing), MediaOutcome::NotFound);
    assert_eq!(
        media_answer_outcome(MediaAnswer::File { path: "x.bin".into(), content_type: Some("audio/mpeg".to_owned()) }),
        MediaOutcome::ServeFile { path: "x.bin".into(), content_type: Some("audio/mpeg".to_owned()) },
    );
    // A non-integer or missing status is 200; no-store underlies handler headers.
    match media_answer_outcome(MediaAnswer::Response { status: None, headers: vec![], body: b"abc".to_vec() }) {
        MediaOutcome::Inline { status, headers, body } => {
            assert_eq!(status, 200);
            assert_eq!(body, b"abc".to_vec());
            assert!(headers.iter().any(|(key, value)| key == "Cache-Control" && value == "no-store"));
        }
        other => panic!("expected inline, got {other:?}"),
    }
    // The handler's own Cache-Control wins.
    match media_answer_outcome(MediaAnswer::Response {
        status: Some(206),
        headers: vec![("Cache-Control".to_owned(), "max-age=1".to_owned())],
        body: vec![],
    }) {
        MediaOutcome::Inline { status, headers, .. } => {
            assert_eq!(status, 206);
            let cache: Vec<_> = headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case("cache-control")).collect();
            assert_eq!(cache.len(), 1);
            assert_eq!(cache[0].1, "max-age=1");
        }
        other => panic!("expected inline, got {other:?}"),
    }
    assert_eq!(
        media_answer_outcome(MediaAnswer::Failed { message: "upstream down".to_owned() }),
        MediaOutcome::Failure { status: 502, body: "Media handler failed: upstream down".to_owned() },
    );
}
