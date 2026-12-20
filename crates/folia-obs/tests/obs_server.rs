use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use folia_obs::{ObsServerConfig, ObsServerHandle};
use serde_json::{Value, json};

fn request(port: u16, target: &str) -> String {
    request_with_method(port, "GET", target)
}

fn request_with_method(port: u16, method: &str, target: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(1200))).unwrap();
    write!(stream, "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text
}

fn open_events(port: u16, token: &str) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
    write!(stream, "GET /obs/events?token={token} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n")
        .unwrap();
    stream
}

fn read_until(stream: &mut TcpStream, needle: &str, timeout: Duration) -> String {
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    while Instant::now() < deadline {
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                bytes.extend_from_slice(&chunk[..count]);
                if String::from_utf8_lossy(&bytes).contains(needle) {
                    break;
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn temp_root() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("folia-obs-server-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("index.html"), "<html>obs</html>").unwrap();
    std::fs::write(root.join("assets/app.js"), "console.log('obs')").unwrap();
    root
}

#[test]
fn loopback_http_static_auth_health_and_sse_match_upstream_contract() {
    let root = temp_root();
    let server = ObsServerHandle::start(ObsServerConfig {
        enabled: true,
        port: 0,
        token: Some("tok".to_owned()),
        static_root: root.clone(),
    })
    .unwrap();
    let port = server.port();
    assert_eq!(server.token(), "tok");

    let health = request(port, "/obs/health");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert!(health.contains("content-type: application/json; charset=utf-8"), "{health}");
    let health_json: Value = serde_json::from_str(health.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(health_json["enabled"], true);
    assert_eq!(health_json["port"], port);
    assert_eq!(health_json["token"], "tok");
    assert_eq!(health_json["url"], format!("http://127.0.0.1:{port}/obs?obs=1&token=tok"));
    assert_eq!(health_json["clientCount"], 0);

    let unauthorized = request(port, "/obs?obs=1&token=wrong");
    assert!(unauthorized.starts_with("HTTP/1.1 401"), "{unauthorized}");
    assert!(unauthorized.contains("{\"error\":\"Unauthorized.\"}"), "{unauthorized}");

    let index = request(port, "/obs?obs=1&token=tok");
    assert!(index.starts_with("HTTP/1.1 200"), "{index}");
    assert!(index.contains("content-type: text/html; charset=utf-8"), "{index}");
    assert!(index.contains("cache-control: no-store"), "{index}");
    assert!(index.ends_with("<html>obs</html>"), "{index}");
    assert!(!index.to_ascii_lowercase().contains("access-control-allow-origin"), "{index}");

    let duplicate_token = request(port, "/obs?obs=1&token=wrong&token=tok");
    assert!(duplicate_token.starts_with("HTTP/1.1 401"), "{duplicate_token}");

    let asset = request(port, "/assets/app.js");
    assert!(asset.starts_with("HTTP/1.1 200"), "{asset}");
    assert!(asset.contains("content-type: text/javascript; charset=utf-8"), "{asset}");
    assert!(asset.contains("cache-control: public, max-age=31536000, immutable"), "{asset}");

    let forbidden = request(port, "/..%2Fsecret");
    assert!(forbidden.starts_with("HTTP/1.1 403"), "{forbidden}");
    let missing = request(port, "/missing.txt");
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");

    let events_unauthorized = request(port, "/obs/events?token=wrong");
    assert!(events_unauthorized.starts_with("HTTP/1.1 401"), "{events_unauthorized}");

    server.publish_config(json!({"seed":"initial","nested":{"n":1}}));
    let mut events = open_events(port, "tok");
    let bootstrap = read_until(&mut events, "\"nested\":{\"n\":1}", Duration::from_millis(1500));
    assert!(bootstrap.contains("content-type: text/event-stream; charset=utf-8"), "{bootstrap}");
    assert!(bootstrap.contains(": connected\n\n"), "{bootstrap}");
    assert!(bootstrap.contains("event: config\ndata: {\"seed\":\"initial\",\"nested\":{\"n\":1}}\n\n"), "{bootstrap}");

    for _ in 0..20 {
        if server.status().client_count == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(server.status().client_count, 1);

    server.publish_clock(json!({"currentTime":1.5,"sentAtMs":20}));
    let broadcast = read_until(&mut events, "event: clock", Duration::from_millis(1500));
    assert!(broadcast.contains("event: clock\ndata: {\"currentTime\":1.5,\"sentAtMs\":20}\n\n"), "{broadcast}");
    drop(events);

    server.publish_config(Value::Null);
    let mut cleared_events = open_events(port, "tok");
    let cleared_bootstrap = read_until(&mut cleared_events, ": connected\n\n", Duration::from_millis(1500));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!cleared_bootstrap.contains("event: config\n"), "{cleared_bootstrap}");
    drop(cleared_events);

    server.set_enabled(false);
    let disabled_health = request(port, "/obs/health");
    assert!(disabled_health.contains("\"enabled\":false"), "{disabled_health}");
    assert!(
        disabled_health.contains(&format!("\"url\":\"http://127.0.0.1:{port}/obs?obs=1&token=tok\"")),
        "{disabled_health}"
    );
    let disabled = request(port, "/obs?obs=1&token=tok");
    assert!(disabled.starts_with("HTTP/1.1 503"), "{disabled}");
    assert!(disabled.contains("{\"error\":\"OBS browser source is disabled.\"}"), "{disabled}");

    drop(server);
    let _ = std::fs::remove_dir_all(root);
}
