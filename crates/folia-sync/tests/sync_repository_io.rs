use folia_sync::{
    SyncCacheEntry, SyncDualTheme, SyncProviderConfig, SyncRemoteState, SyncRepositoryHost, SyncTheme,
    SyncedThemeRecord, SyncedThemeSource, ThemeBucketInput, ThemeSyncRegistryRecord, ThemeSyncWatermark,
    build_theme_bucket_summaries, hydrate_legacy_netease_theme_sync_records, merge_local_themes_into_records,
    push_missing_local_themes_to_remote,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
struct MemoryHost {
    watermark: Option<ThemeSyncWatermark>,
    cache: HashMap<String, Value>,
    cache_entries: Vec<SyncCacheEntry>,
    registry: Vec<ThemeSyncRegistryRecord>,
    successes: Vec<String>,
}

impl SyncRepositoryHost for MemoryHost {
    fn read_watermark(&mut self) -> Option<ThemeSyncWatermark> {
        self.watermark.clone()
    }

    fn write_watermark(&mut self, watermark: &ThemeSyncWatermark) {
        self.watermark = Some(watermark.clone());
    }

    fn cache_entries_by_prefix(&mut self, prefix: &str) -> Vec<SyncCacheEntry> {
        self.cache_entries.iter().filter(|entry| entry.key.starts_with(prefix)).cloned().collect()
    }

    fn get_cache(&mut self, key: &str) -> Option<Value> {
        self.cache.get(key).cloned()
    }

    fn save_cache(&mut self, key: &str, value: Value) {
        self.cache.insert(key.to_owned(), value);
    }

    fn registry_records(&mut self) -> Vec<ThemeSyncRegistryRecord> {
        self.registry.clone()
    }

    fn upsert_registry_records(&mut self, records: &[ThemeSyncRegistryRecord]) {
        for record in records {
            if let Some(existing) = self.registry.iter_mut().find(|existing| existing.fingerprint == record.fingerprint)
            {
                *existing = record.clone();
            } else {
                self.registry.push(record.clone());
            }
        }
    }

    fn set_sync_success(&mut self, updated_at: &str) {
        self.successes.push(updated_at.to_owned());
    }
}

fn theme(name: &str) -> SyncDualTheme {
    let side = |suffix: &str| SyncTheme {
        name: format!("{name}-{suffix}"),
        background_color: "#000000".to_owned(),
        primary_color: "#ffffff".to_owned(),
        accent_color: "#ff0000".to_owned(),
        secondary_color: "#00ff00".to_owned(),
        font_style: "system".to_owned(),
        animation_intensity: "medium".to_owned(),
        word_colors: None,
        lyrics_icons: None,
        provider: None,
        description: None,
    };
    SyncDualTheme { light: side("light"), dark: side("dark") }
}

fn registry_record(fingerprint: &str, updated_at: &str) -> ThemeSyncRegistryRecord {
    ThemeSyncRegistryRecord {
        fingerprint: fingerprint.to_owned(),
        cache_key: format!("cache-{fingerprint}"),
        updated_at: updated_at.to_owned(),
        source: SyncedThemeSource::Manual,
    }
}

#[test]
fn legacy_hydration_and_merge_follow_upstream_storage_contract() {
    let mut host = MemoryHost::default();
    host.cache_entries.push(SyncCacheEntry { key: "dual_theme_123".to_owned(), timestamp_ms: 1_704_067_200_000.0 });
    hydrate_legacy_netease_theme_sync_records(&mut host);
    assert_eq!(host.registry.len(), 1);
    assert_eq!(host.registry[0].fingerprint, "netease:id:123");
    assert_eq!(host.registry[0].cache_key, "dual_theme_123");
    assert_eq!(host.registry[0].updated_at, "2024-01-01T00:00:00.000Z");

    let local = registry_record("fp-local", "2024-01-03T00:00:00.000Z");
    host.registry.push(local.clone());
    host.cache.insert(local.cache_key.clone(), serde_json::to_value(theme("same")).unwrap_or(Value::Null));
    let remote = SyncedThemeRecord {
        fingerprint: "fp-local".to_owned(),
        theme: theme("same"),
        updated_at: "2024-01-02T00:00:00.000Z".to_owned(),
        source: SyncedThemeSource::Auto,
    };
    let merged = merge_local_themes_into_records(&mut host, &[remote.clone()]);
    assert_eq!(merged, vec![remote.clone()]);
    let aligned = host.registry.iter().find(|record| record.fingerprint == "fp-local").unwrap();
    assert_eq!(aligned.updated_at, remote.updated_at);
    assert_eq!(aligned.source, remote.source);
}

async fn serve_once(path: &'static str, response: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = [0_u8; 8192];
        let read = socket.read(&mut buffer).await.unwrap();
        let request = String::from_utf8_lossy(&buffer[..read]);
        assert!(request.starts_with(&format!("GET {path} HTTP/1.1")), "request: {request}");
        let body = response.as_bytes();
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            body.len(),
            response
        );
        socket.write_all(response.as_bytes()).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn no_diff_repository_flow_fetches_manifest_and_writes_watermark() {
    let local = registry_record("fp-synced", "2024-01-02T00:00:00.000Z");
    let buckets = build_theme_bucket_summaries(&[ThemeBucketInput {
        fingerprint: local.fingerprint.clone(),
        updated_at: local.updated_at.clone(),
    }]);
    let bucket = buckets.iter().find(|bucket| bucket.count > 0).expect("local record bucket");
    let manifest = json!({
        "schemaVersion": 1,
        "bucketCount": 256,
        "buckets": [bucket],
    })
    .to_string();
    let leaked: &'static str = Box::leak(manifest.into_boxed_str());
    let url = serve_once("/themes/manifest", leaked).await;
    let config = SyncProviderConfig {
        provider: "sync-server".to_owned(),
        enabled: true,
        worker_base_url: url,
        auth_token: "token".to_owned(),
    };
    let mut host = MemoryHost::default();
    host.registry.push(local);
    let state = SyncRemoteState {
        schema_version: 1,
        settings_updated_at: None,
        themes_updated_at: Some("2024-01-03T00:00:00.000Z".to_owned()),
        theme_count: 1,
    };
    let output = push_missing_local_themes_to_remote(&config, &mut host, Some(state)).await.unwrap();
    assert!(output.skipped_remote_theme_scan);
    assert_eq!(output.uploaded_count, 0);
    assert!(host.watermark.is_some());
}
