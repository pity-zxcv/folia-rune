use folia_sync::{
    SyncFileStore, SyncRepositoryHost, ThemeRegistryStorage, ThemeSyncRegistryRecord, ThemeSyncWatermark,
    read_theme_sync_registry,
};
use serde_json::json;

fn temp_root(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("folia-sync-file-store-{name}-{}", std::process::id()))
}

#[test]
fn file_store_persists_cache_registry_watermark_and_migration() {
    let root = temp_root("roundtrip");
    let _ = std::fs::remove_dir_all(&root);
    let record = ThemeSyncRegistryRecord {
        fingerprint: "fp".to_owned(),
        cache_key: "cache".to_owned(),
        updated_at: "2024-01-02T00:00:00.000Z".to_owned(),
        source: folia_sync::SyncedThemeSource::Auto,
    };
    let watermark = ThemeSyncWatermark {
        remote_themes_updated_at: Some("2024-01-03T00:00:00.000Z".to_owned()),
        remote_theme_count: 1,
        local_registry_signature: "sig".to_owned(),
    };
    {
        let mut store = SyncFileStore::open(&root);
        store.save_cache("cache", json!({"light":{"name":"x"}}));
        store.upsert_registry_records(std::slice::from_ref(&record));
        store.write_watermark(&watermark);
    }
    let mut reopened = SyncFileStore::open(&root);
    assert_eq!(reopened.get_cache("cache"), Some(json!({"light":{"name":"x"}})));
    assert_eq!(reopened.registry_records(), vec![record.clone()]);
    assert_eq!(reopened.read_watermark(), Some(watermark));

    reopened.set_legacy_registry_raw(Some(
        json!({"legacy":{"fingerprint":"legacy","cacheKey":"cache-legacy","updatedAt":"2024-01-01T00:00:00.000Z","source":"manual"}}).to_string(),
    ));
    let read = read_theme_sync_registry(&mut reopened);
    assert!(read.contains_key("legacy"));
    assert_eq!(reopened.read_legacy_raw(), None);
    let _ = std::fs::remove_dir_all(&root);
}
