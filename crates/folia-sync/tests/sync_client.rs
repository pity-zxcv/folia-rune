use folia_sync::{SyncClient, SyncProviderConfig, parse_sync_library_export_bundle};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
struct Expected {
    method: &'static str,
    path: &'static str,
    body: Option<&'static str>,
    response: &'static str,
}

async fn serve(expected: Vec<Expected>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap_or_else(|_| panic!("bind"));
    let addr = listener.local_addr().unwrap_or_else(|_| panic!("addr"));
    let handle = tokio::spawn(async move {
        let mut captured = Vec::new();
        for expected in expected {
            let (mut socket, _) = listener.accept().await.unwrap_or_else(|_| panic!("accept"));
            let mut bytes = Vec::new();
            let mut buffer = [0_u8; 8192];
            let request = loop {
                let read = socket.read(&mut buffer).await.unwrap_or_else(|_| panic!("read"));
                if read == 0 {
                    break String::from_utf8_lossy(&bytes).to_string();
                }
                bytes.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&bytes).to_string();
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let head = &text[..head_end];
                    let content_length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if text.len() >= head_end + 4 + content_length {
                        break text;
                    }
                }
            };
            assert!(
                request.starts_with(&format!("{} {} HTTP/1.1", expected.method, expected.path)),
                "request line: {request}"
            );
            assert!(request.to_ascii_lowercase().contains("accept: application/json"), "accept: {request}");
            assert!(request.contains("authorization: Bearer token"), "authorization: {request}");
            if let Some(body) = expected.body {
                assert!(
                    request.to_ascii_lowercase().contains("content-type: application/json"),
                    "content-type: {request}"
                );
                let actual_body = request.split("\r\n\r\n").nth(1).unwrap_or_default();
                let actual_json: Value = serde_json::from_str(actual_body).unwrap_or(Value::Null);
                let expected_json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                assert_eq!(actual_json, expected_json, "body mismatch: {request}");
            }
            let body = expected.response.as_bytes();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                expected.response
            );
            socket.write_all(response.as_bytes()).await.unwrap_or_else(|_| panic!("write"));
            captured.push(request);
        }
        captured
    });
    (format!("http://{addr}"), handle)
}

fn config(url: String) -> SyncProviderConfig {
    SyncProviderConfig {
        provider: "sync-server".to_owned(),
        enabled: true,
        worker_base_url: url,
        auth_token: "token".to_owned(),
    }
}

fn settings_record() -> folia_sync::SyncedSettingsRecord {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sync-core-fixtures.json")).unwrap_or(Value::Null);
    let bundle = fixture.get("bundle").and_then(Value::as_array).and_then(|case| case.first()).unwrap_or(&Value::Null);
    parse_sync_library_export_bundle(bundle)
        .unwrap_or_else(|| panic!("bundle"))
        .settings
        .unwrap_or_else(|| panic!("settings"))
}

#[tokio::test]
async fn client_uses_upstream_paths_headers_and_bodies() {
    let settings = settings_record();
    let settings_body = serde_json::to_string(&settings).unwrap_or_default();
    let leaked_body: &'static str = Box::leak(settings_body.into_boxed_str());
    let (url, server) = serve(vec![
        Expected {
            method: "GET",
            path: "/health",
            body: None,
            response: r#"{"ok":true,"schemaVersion":1,"backend":"test"}"#,
        },
        Expected { method: "PUT", path: "/settings", body: Some(leaked_body), response: r#"{"ok":true}"# },
        Expected {
            method: "POST",
            path: "/themes/get",
            body: Some(r#"{"fingerprints":["a","b"]}"#),
            response: r#"{"themes":[]}"#,
        },
        Expected {
            method: "POST",
            path: "/themes/list",
            body: Some(r#"{"cursor":null,"limit":500}"#),
            response: r#"{"themes":[],"cursor":null}"#,
        },
    ])
    .await;

    let client = SyncClient::new(config(url));
    let health = client.test_connection().await.unwrap_or_else(|_| panic!("health"));
    assert!(health.ok);
    client.put_remote_settings(&settings).await.unwrap_or_else(|_| panic!("put settings"));
    let themes = client
        .get_remote_themes(&["a".to_owned(), "b".to_owned(), "a".to_owned()])
        .await
        .unwrap_or_else(|_| panic!("get themes"));
    assert!(themes.is_empty());
    let page = client.list_remote_themes(None, None).await.unwrap_or_else(|_| panic!("list"));
    assert!(page.cursor.is_none());
    let captured = server.await.unwrap_or_else(|_| panic!("server"));
    assert_eq!(captured.len(), 4);
}
