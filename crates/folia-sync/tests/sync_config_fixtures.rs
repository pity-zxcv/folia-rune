use std::collections::BTreeMap;

use folia_sync::{
    SYNC_CONFIG_STORAGE_KEY, SYNC_STATUS_STORAGE_KEY, SyncConfigStorage, SyncProviderConfig, SyncRuntimeStatusPatch,
    SyncStatusState, get_sync_config, get_sync_status, save_sync_config, set_sync_status, sync_config_is_configured,
};
use serde_json::{Value, json};

#[derive(Default)]
struct MemoryStorage {
    values: BTreeMap<String, String>,
    events: Vec<&'static str>,
}

impl SyncConfigStorage for MemoryStorage {
    fn read_key(&mut self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    fn write_key(&mut self, key: &str, value: &str) {
        self.values.insert(key.to_owned(), value.to_owned());
    }

    fn notify_sync_config_changed(&mut self) {
        self.events.push("config");
    }

    fn notify_sync_status_changed(&mut self) {
        self.events.push("status");
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/sync-config-fixture.json")).unwrap()
}

fn config_json(config: &folia_sync::SyncProviderConfig) -> Value {
    serde_json::to_value(config).unwrap()
}

#[test]
fn sync_config_storage_semantics_match_upstream() {
    let fixture = fixture();
    let mut storage = MemoryStorage::default();
    assert_eq!(config_json(&get_sync_config(&mut storage)), fixture["absentConfig"]);
    assert_eq!(serde_json::to_value(get_sync_status(&mut storage)).unwrap(), fixture["absentStatus"]);
    assert_eq!(sync_config_is_configured(&mut storage), fixture["absentConfigured"].as_bool().unwrap());

    storage.values.insert(
        SYNC_CONFIG_STORAGE_KEY.to_owned(),
        json!({
            "provider":"ignored-provider",
            "enabled":1,
            "workerBaseUrl":"  https://worker.example.com///  ",
            "authToken":"  token-value  ",
            "extra":"kept?"
        })
        .to_string(),
    );
    let mut expected_partial = fixture["partialConfig"].clone();
    expected_partial.as_object_mut().unwrap().remove("extra");
    assert_eq!(config_json(&get_sync_config(&mut storage)), expected_partial);
    assert_eq!(sync_config_is_configured(&mut storage), fixture["partialConfigured"].as_bool().unwrap());

    storage.values.insert(SYNC_CONFIG_STORAGE_KEY.to_owned(), "{bad json".to_owned());
    assert_eq!(config_json(&get_sync_config(&mut storage)), fixture["malformedConfig"]);
    storage.values.insert(SYNC_CONFIG_STORAGE_KEY.to_owned(), "7".to_owned());
    assert_eq!(config_json(&get_sync_config(&mut storage)), fixture["numericConfig"]);

    save_sync_config(
        &mut storage,
        &SyncProviderConfig {
            provider: "other-provider".to_owned(),
            enabled: true,
            worker_base_url: "  https://worker.example.com///  ".to_owned(),
            auth_token: "  token-value  ".to_owned(),
        },
    );
    assert_eq!(storage.values.get(SYNC_CONFIG_STORAGE_KEY).map(String::as_str), fixture["savedConfigRaw"].as_str());
    assert_eq!(config_json(&get_sync_config(&mut storage)), fixture["savedConfig"]);

    save_sync_config(
        &mut storage,
        &SyncProviderConfig {
            provider: "sync-server".to_owned(),
            enabled: false,
            worker_base_url: String::new(),
            auth_token: String::new(),
        },
    );
    assert_eq!(sync_config_is_configured(&mut storage), fixture["disabledConfigured"].as_bool().unwrap());

    storage.values.insert(
        SYNC_STATUS_STORAGE_KEY.to_owned(),
        json!({"state":"success","lastSyncAt":"2024-01-02T00:00:00.000Z","lastError":null}).to_string(),
    );
    assert_eq!(serde_json::to_value(get_sync_status(&mut storage)).unwrap(), fixture["initialStatus"]);
    set_sync_status(
        &mut storage,
        &SyncRuntimeStatusPatch {
            state: Some(SyncStatusState::Error),
            last_sync_at: None,
            last_error: Some(Some("failed".to_owned())),
        },
    );
    assert_eq!(serde_json::to_value(get_sync_status(&mut storage)).unwrap(), fixture["patchedStatus"]);
    assert_eq!(storage.values.get(SYNC_STATUS_STORAGE_KEY).map(String::as_str), fixture["patchedStatusRaw"].as_str());
    set_sync_status(
        &mut storage,
        &SyncRuntimeStatusPatch {
            state: Some(SyncStatusState::Idle),
            last_sync_at: Some(None),
            last_error: Some(None),
        },
    );
    assert_eq!(serde_json::to_value(get_sync_status(&mut storage)).unwrap(), fixture["clearedStatus"]);
    assert_eq!(serde_json::to_value(&storage.events).unwrap(), fixture["events"]);
}

#[test]
fn file_store_persists_sync_config_and_status() {
    let root = std::env::temp_dir().join(format!("folia-sync-config-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let config = SyncProviderConfig {
        provider: "ignored".to_owned(),
        enabled: true,
        worker_base_url: " https://worker.example.com/ ".to_owned(),
        auth_token: " token ".to_owned(),
    };
    {
        let mut store = folia_sync::SyncFileStore::open(&root);
        save_sync_config(&mut store, &config);
        set_sync_status(
            &mut store,
            &SyncRuntimeStatusPatch {
                state: Some(SyncStatusState::Success),
                last_sync_at: Some(Some("2024-01-02T00:00:00.000Z".to_owned())),
                last_error: Some(None),
            },
        );
    }
    let mut reopened = folia_sync::SyncFileStore::open(&root);
    let read_config = get_sync_config(&mut reopened);
    assert!(read_config.enabled);
    assert_eq!(read_config.worker_base_url, "https://worker.example.com");
    assert_eq!(get_sync_status(&mut reopened).state, SyncStatusState::Success);
    let _ = std::fs::remove_dir_all(&root);
}
