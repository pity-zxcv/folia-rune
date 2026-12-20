//! Session partition isolation of the production transport: per-partition cookie jars, resolution
//! semantics verbatim (own `persist:folium.<mod>.<name>`, claimed passthrough, invalid-name error),
//! clearStorageData resetting the jar, notePartition tracking, and intercept bookkeeping — all against
//! a scripted loopback HTTP server, credential-free and offline-safe.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

use serde_json::{Value, json};

use folia_mods_runtime::ProductionMainEntryHost;
use folia_mods_runtime::main_entry_host::MainEntryHost;

/// A one-shot-per-connection loopback server: `/set` answers Set-Cookie, `/check` echoes the Cookie
/// header back in the body. Anything else 404s.
fn scripted_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    return;
                }
                let mut cookie = String::new();
                let mut content_length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(value) = lower.strip_prefix("cookie:") {
                        cookie = value.trim().to_owned();
                    }
                    if let Some(value) = lower.strip_prefix("content-length:") {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                }
                if content_length > 0 {
                    let mut sink = vec![0u8; content_length];
                    let _ = reader.read_exact(&mut sink);
                }
                let path = request_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, body, extra) = match path {
                    "/set" => (200, "set".to_owned(), "Set-Cookie: session=abc123; Path=/\r\n".to_owned()),
                    "/check" => (200, cookie, String::new()),
                    _ => (404, "nope".to_owned(), String::new()),
                };
                let mut stream = stream;
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n{extra}\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn temp_root(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("folia-part-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn invoke(host: &ProductionMainEntryHost, mod_id: &str, service: &str, action: &str, payload: Value) -> Value {
    serde_json::from_str(&host.invoke(mod_id, service, action, &payload)).unwrap()
}

fn ok(envelope: &Value) -> &Value {
    assert_eq!(envelope.get("ok"), Some(&Value::Bool(true)), "envelope: {envelope}");
    envelope.get("result").unwrap()
}

fn err(envelope: &Value) -> String {
    envelope.pointer("/error/message").and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn body_of(envelope: &Value) -> String {
    use base64::Engine;
    let b64 = ok(envelope).get("bodyBase64").and_then(Value::as_str).unwrap_or_default();
    String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b64).unwrap()).unwrap()
}

fn fetch(host: &ProductionMainEntryHost, mod_id: &str, url: &str, session: Option<&str>) -> Value {
    invoke(
        host,
        mod_id,
        "net",
        "request",
        json!({ "url": url, "method": "GET", "headers": {}, "timeoutMs": 5000, "session": session }),
    )
}

#[test]
fn cookies_isolate_per_partition_and_share_within() {
    let base = scripted_server();
    let root = temp_root("cookies");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("alpha", vec![], true, vec![], vec![]);
    host.declare_mod("beta", vec![], true, vec![], vec![]);

    // alpha's session "login" picks up the cookie…
    let set = fetch(&host, "alpha", &format!("{base}/set"), Some("login"));
    assert_eq!(ok(&set).get("status").and_then(Value::as_u64), Some(200));
    // …and carries it inside the same session.
    let check = fetch(&host, "alpha", &format!("{base}/check"), Some("login"));
    assert!(body_of(&check).contains("session=abc123"), "same partition must carry the cookie: {}", body_of(&check));

    // alpha's OTHER session does not see it.
    let check = fetch(&host, "alpha", &format!("{base}/check"), Some("other"));
    assert!(!body_of(&check).contains("session=abc123"), "partitions of one mod must not share cookies");

    // beta's same-named session — a different partition, since own partitions are mod-scoped — neither.
    let check = fetch(&host, "beta", &format!("{base}/check"), Some("login"));
    assert!(!body_of(&check).contains("session=abc123"), "partitions across mods must not share cookies");

    // No session at all: the shared default transport, no cookies from any partition.
    let check = fetch(&host, "alpha", &format!("{base}/check"), None);
    assert!(!body_of(&check).contains("session=abc123"));

    // clearStorageData resets the jar: the cookie is gone from alpha's login partition.
    let partition = ok(&invoke(&host, "alpha", "net", "partitionOf", json!({ "name": "login" }))).as_str().unwrap().to_owned();
    assert_eq!(partition, "persist:folium.alpha.login");
    invoke(&host, "alpha", "net", "sessionClearStorage", json!({ "partition": partition }));
    let check = fetch(&host, "alpha", &format!("{base}/check"), Some("login"));
    assert!(!body_of(&check).contains("session=abc123"), "clearStorageData must reset the partition's jar");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn partition_resolution_is_upstream_verbatim() {
    let root = temp_root("resolve");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("alpha", vec![], true, vec![], vec![]);
    host.declare_mod_partitions("alpha", vec!["persist:legacy-nas".to_owned()]);

    // Own partition naming, dot-separated so mod/session hyphen collisions cannot merge.
    let own = invoke(&host, "alpha", "net", "partitionOf", json!({ "name": "bar-login" }));
    assert_eq!(ok(&own), &Value::String("persist:folium.alpha.bar-login".to_owned()));
    // A claimed partition passes through verbatim.
    let claimed = invoke(&host, "alpha", "net", "partitionOf", json!({ "name": "persist:legacy-nas" }));
    assert_eq!(ok(&claimed), &Value::String("persist:legacy-nas".to_owned()));
    // Invalid names throw upstream's exact message.
    let invalid = invoke(&host, "alpha", "net", "partitionOf", json!({ "name": "Bad_Name!" }));
    assert_eq!(
        err(&invalid),
        "net.session requires a partition name matching /^[a-z0-9][a-z0-9-]{0,63}$/ or a claimed one"
    );
    // notePartition: the used names are remembered per mod for "clear data".
    assert!(host.partitions_of("alpha").contains(&"persist:folium.alpha.bar-login".to_owned()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn intercept_registers_once_per_partition_and_scheme() {
    let root = temp_root("intercept");
    let host = ProductionMainEntryHost::new(root.clone());
    let partition = "persist:folium.alpha.login";
    let first = invoke(&host, "alpha", "net", "sessionIntercept", json!({ "partition": partition, "scheme": "https" }));
    assert_eq!(first.get("ok"), Some(&Value::Bool(true)));
    let second = invoke(&host, "alpha", "net", "sessionIntercept", json!({ "partition": partition, "scheme": "https" }));
    assert!(err(&second).contains("a handler already exists for https"), "got {}", err(&second));
    // The other scheme is still free; the undo frees the first.
    let other = invoke(&host, "alpha", "net", "sessionIntercept", json!({ "partition": partition, "scheme": "http" }));
    assert_eq!(other.get("ok"), Some(&Value::Bool(true)));
    invoke(&host, "alpha", "net", "sessionUnintercept", json!({ "partition": partition, "scheme": "https" }));
    let again = invoke(&host, "alpha", "net", "sessionIntercept", json!({ "partition": partition, "scheme": "https" }));
    assert_eq!(again.get("ok"), Some(&Value::Bool(true)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn proxy_config_round_trips_in_pac_shape() {
    let root = temp_root("proxy");
    let host = ProductionMainEntryHost::new(root.clone());
    let partition = "persist:folium.alpha.login";
    let direct = invoke(&host, "alpha", "net", "sessionResolveProxy", json!({ "partition": partition, "url": "https://x.example.com" }));
    assert_eq!(ok(&direct), &Value::String("DIRECT".to_owned()));
    invoke(
        &host,
        "alpha",
        "net",
        "sessionSetProxy",
        json!({ "partition": partition, "config": { "proxyRules": "http://127.0.0.1:8888" } }),
    );
    let proxied = invoke(&host, "alpha", "net", "sessionResolveProxy", json!({ "partition": partition, "url": "https://x.example.com" }));
    assert_eq!(ok(&proxied), &Value::String("PROXY 127.0.0.1:8888".to_owned()));
    // clearStorageData keeps the proxy configuration — it is configuration, not storage.
    invoke(&host, "alpha", "net", "sessionClearStorage", json!({ "partition": partition }));
    let still = invoke(&host, "alpha", "net", "sessionResolveProxy", json!({ "partition": partition, "url": "https://x.example.com" }));
    assert_eq!(ok(&still), &Value::String("PROXY 127.0.0.1:8888".to_owned()));
    let _ = std::fs::remove_dir_all(&root);
}

/// persist: sessions write cookies through restarts — upstream's jar is on disk continuously, and a
/// sign-in must survive an app restart. A fresh host over the same userData reads the partition's
/// cookies back.
#[test]
fn partition_cookies_persist_across_host_instances() {
    let base = scripted_server();
    let root = temp_root("persist");
    let partition = "persist:folium.fnmusic.main";
    let _ = partition; // the backing file name below

    let cookie_of = |host: &ProductionMainEntryHost| {
        let envelope = invoke(host, "fnmusic", "net", "request", json!({
            "url": format!("{base}/check"), "method": "GET", "session": "main"
        }));
        ok(&envelope).get("bodyBase64").and_then(Value::as_str).map(|b64| {
            use base64::Engine;
            String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b64).unwrap()).unwrap()
        }).unwrap()
    };

    let first = ProductionMainEntryHost::new(root.clone());
    first.declare_mod("fnmusic", vec![], true, vec![], vec![]);
    invoke(&first, "fnmusic", "net", "request", json!({ "url": format!("{base}/set"), "method": "GET", "session": "main" }));
    assert!(cookie_of(&first).contains("session=abc123"), "the live jar carries the cookie");
    drop(first);

    // A new host instance — the restart — has not a single byte in memory, yet the cookie is back.
    let second = ProductionMainEntryHost::new(root.clone());
    second.declare_mod("fnmusic", vec![], true, vec![], vec![]);
    assert!(cookie_of(&second).contains("session=abc123"), "the persisted jar survived the restart");

    // clearStorageData wipes storage wholesale: the jar resets AND the backing file is gone.
    invoke(&second, "fnmusic", "net", "sessionClearStorage", json!({ "partition": partition, "options": {} }));
    assert!(!cookie_of(&second).contains("session=abc123"));
    assert!(!root.join("Partitions").join(format!("{partition}.json")).exists(), "the backing file is cleared too");

    let third = ProductionMainEntryHost::new(root.clone());
    third.declare_mod("fnmusic", vec![], true, vec![], vec![]);
    assert!(!cookie_of(&third).contains("session=abc123"), "the clear survives restarts as well");
}

/// Upstream's `mods.sourcePartitions` record persists across restarts: "clear data" must know every
/// partition a source ever used, even ones it touched before the previous shutdown.
#[test]
fn noted_partitions_persist_across_host_instances() {
    let root = temp_root("noted");
    let first = ProductionMainEntryHost::new(root.clone());
    first.declare_mod("fnmusic", vec![], true, vec![], vec![]);
    invoke(&first, "fnmusic", "net", "partitionOf", json!({ "name": "main" }));
    assert_eq!(first.partitions_of("fnmusic"), vec!["persist:folium.fnmusic.main".to_owned()]);
    drop(first);

    let second = ProductionMainEntryHost::new(root.clone());
    assert_eq!(second.partitions_of("fnmusic"), vec!["persist:folium.fnmusic.main".to_owned()], "the record survived the restart");
}

#[test]
fn sessionless_default_transport_carries_and_persists_cookies_like_upstreams_default_session() {
    // Upstream's default Electron session persists cookies in the profile; session-less traffic
    // relies on them (the audit's nuance, now closed). The jar must be the default session's own:
    // partition cookies never leak into it, nor its cookies into any partition.
    let base = scripted_server();
    let root = temp_root("default-jar");
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("alpha", vec![], true, vec![], vec![]);

    // A session-less round trip picks the cookie up…
    let set = fetch(&host, "alpha", &format!("{base}/set"), None);
    assert_eq!(ok(&set).get("status").and_then(Value::as_u64), Some(200));
    // …and carries it on the next session-less request.
    let check = fetch(&host, "alpha", &format!("{base}/check"), None);
    assert!(body_of(&check).contains("session=abc123"), "default session must carry its cookie: {}", body_of(&check));

    // The cookie does not leak into any named partition.
    let check = fetch(&host, "alpha", &format!("{base}/check"), Some("login"));
    assert!(!body_of(&check).contains("session=abc123"), "the default jar must not leak into partitions");

    // A partition's cookie does not leak back into the default session either: seed the partition
    // at a second server (same cookie name, distinguishable value is not needed — the absence test
    // above already proves direction one; this direction is covered by the isolation fixture).
    // Persistence: a fresh host over the same user-data root still carries the cookie session-less.
    drop(host);
    let host = ProductionMainEntryHost::new(root.clone());
    host.declare_mod("alpha", vec![], true, vec![], vec![]);
    let check = fetch(&host, "alpha", &format!("{base}/check"), None);
    assert!(
        body_of(&check).contains("session=abc123"),
        "the default session must persist cookies across restarts: {}",
        body_of(&check)
    );
    assert!(root.join("default-session-cookies.json").is_file(), "the jar backing file must exist");
}
