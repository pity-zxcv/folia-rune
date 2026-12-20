use folia_sync::{
    SyncCacheEntry, SyncNowOptions, SyncProviderConfig, SyncRepositoryHost, SyncRuntimeStatus, SyncedSettingsApplyOp,
    ThemeSyncWatermark, export_sync_library_bundle, import_sync_library_bundle, is_sync_library_export_bundle,
    sync_now,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, atomic::AtomicBool};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
struct Host {
    config: Option<SyncProviderConfig>,
    watermark: Option<ThemeSyncWatermark>,
    cache: HashMap<String, Value>,
    registry: Vec<folia_sync::ThemeSyncRegistryRecord>,
    local_settings_updated_at: Option<String>,
    applied_ops: Vec<SyncedSettingsApplyOp>,
    statuses: Vec<SyncRuntimeStatus>,
    events: usize,
}

impl SyncRepositoryHost for Host {
    fn read_watermark(&mut self) -> Option<ThemeSyncWatermark> {
        self.watermark.clone()
    }
    fn write_watermark(&mut self, watermark: &ThemeSyncWatermark) {
        self.watermark = Some(watermark.clone());
    }
    fn cache_entries_by_prefix(&mut self, _prefix: &str) -> Vec<SyncCacheEntry> {
        Vec::new()
    }
    fn get_cache(&mut self, key: &str) -> Option<Value> {
        self.cache.get(key).cloned()
    }
    fn save_cache(&mut self, key: &str, value: Value) {
        self.cache.insert(key.to_owned(), value);
    }
    fn registry_records(&mut self) -> Vec<folia_sync::ThemeSyncRegistryRecord> {
        self.registry.clone()
    }
    fn upsert_registry_records(&mut self, records: &[folia_sync::ThemeSyncRegistryRecord]) {
        for record in records {
            if let Some(existing) = self.registry.iter_mut().find(|existing| existing.fingerprint == record.fingerprint)
            {
                *existing = record.clone();
            } else {
                self.registry.push(record.clone());
            }
        }
    }
    fn set_sync_success(&mut self, _updated_at: &str) {}
}

impl folia_sync::SyncCoordinatorHost for Host {
    fn sync_config(&mut self) -> Option<SyncProviderConfig> {
        self.config.clone()
    }
    fn local_settings_updated_at(&mut self) -> Option<String> {
        self.local_settings_updated_at.clone()
    }
    fn set_local_settings_updated_at(&mut self, updated_at: &str) {
        self.local_settings_updated_at = Some(updated_at.to_owned());
    }
    fn read_syncable_settings_state(&mut self) -> Value {
        json!({"visualizerMode":"local"})
    }
    fn apply_synced_settings_ops(&mut self, ops: &[SyncedSettingsApplyOp]) {
        self.applied_ops.extend(ops.iter().cloned());
    }
    fn set_applying_remote_settings(&mut self, _applying: bool) {}
    fn set_sync_status(&mut self, status: SyncRuntimeStatus) {
        self.statuses.push(status);
    }
    fn dispatch_themes_synced_event(&mut self) {
        self.events += 1;
    }
}

async fn serve_responses(responses: HashMap<&'static str, String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = responses.len();
    let handle = tokio::spawn(async move {
        let mut captured = Vec::new();
        for _ in 0..count {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0_u8; 8192];
            let request = loop {
                let read = socket.read(&mut buffer).await.unwrap();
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
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if text.len() >= head_end + 4 + content_length {
                        break text;
                    }
                }
            };
            let method = request.split_whitespace().next().unwrap_or_default().to_owned();
            let path = request.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let route = format!("{method} {path}");
            let body = responses.get(route.as_str()).unwrap_or_else(|| panic!("unexpected route {route}"));
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            captured.push(route);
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

#[tokio::test]
async fn sync_now_full_options_matches_upstream_result_and_request_order() {
    let responses = HashMap::from([
        (
            "GET /state",
            json!({"schemaVersion":1,"settingsUpdatedAt":"2024-01-02T00:00:00.000Z","themesUpdatedAt":"2024-01-03T00:00:00.000Z","themeCount":2}).to_string(),
        ),
        ("GET /settings", json!({"schemaVersion":1,"updatedAt":"2024-01-02T01:00:00.000Z","data":{"visualizerMode":"tune"}}).to_string()),
        ("PUT /settings", json!({"ok":true}).to_string()),
    ]);
    let (url, server) = serve_responses(responses).await;
    let mut host = Host::default();
    host.config = Some(config(url));
    let result = sync_now(
        &mut host,
        SyncNowOptions { sync_themes: Some(false), apply_remote_settings: true, push_settings: true },
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .expect("sync result");
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/sync-coordinator-fixtures.json")).unwrap_or(Value::Null);
    assert_eq!(serde_json::to_value(&result).unwrap_or(Value::Null), *fixture.get("fullResult").unwrap());
    assert_eq!(host.applied_ops.iter().map(|op| op.name.as_str()).collect::<Vec<_>>(), vec!["handleSetVisualizerMode"]);
    assert_eq!(host.statuses.first().map(|status| status.state), Some(folia_sync::SyncStatusState::Syncing));
    assert_eq!(host.statuses.last().map(|status| status.state), Some(folia_sync::SyncStatusState::Success));
    assert_eq!(server.await.unwrap(), vec!["GET /state", "GET /settings", "PUT /settings"]);
}

#[tokio::test]
async fn export_and_import_follow_upstream_host_composition() {
    let responses = HashMap::from([("POST /themes/list", json!({"themes":[],"cursor":null}).to_string())]);
    let (url, server) = serve_responses(responses).await;
    let mut host = Host::default();
    host.config = Some(config(url));
    let bundle = export_sync_library_bundle(&mut host).await.expect("export");
    assert_eq!(bundle.kind, "folia-sync-export");
    assert!(bundle.themes.is_empty());
    assert_eq!(server.await.unwrap(), vec!["POST /themes/list"]);

    let bundle_value = serde_json::to_value(&bundle).unwrap_or(Value::Null);
    assert!(is_sync_library_export_bundle(&bundle_value));
    assert!(import_sync_library_bundle(&mut host, &bundle_value, Some(false)).await.expect("import"));
    assert_eq!(host.statuses.last().map(|status| status.state), Some(folia_sync::SyncStatusState::Success));
}
