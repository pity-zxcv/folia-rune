use serde::{Deserialize, Serialize};

use crate::config::{is_sync_configured, normalize_config, normalized_config_for_storage};
use crate::{SyncProviderConfig, SyncRuntimeStatus, SyncStatusState};

pub const SYNC_CONFIG_STORAGE_KEY: &str = "folia_sync_config_v1";
pub const SYNC_STATUS_STORAGE_KEY: &str = "folia_sync_status_v1";

/// Host key-value and notification boundary for upstream localStorage + window events.
pub trait SyncConfigStorage {
    fn read_key(&mut self, key: &str) -> Option<String>;
    fn write_key(&mut self, key: &str, value: &str);
    fn notify_sync_config_changed(&mut self) {}
    fn notify_sync_status_changed(&mut self) {}
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRuntimeStatusPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SyncStatusState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<Option<String>>,
}

fn read_json_value<S: SyncConfigStorage + ?Sized>(storage: &mut S, key: &str) -> Option<serde_json::Value> {
    serde_json::from_str(&storage.read_key(key)?).ok()
}

/// `getSyncConfig` over the host key-value store. Unknown stored properties are not retained in Rust's
/// typed config object; upstream's typed consumers do not read them, and `saveSyncConfig` drops them too.
pub fn get_sync_config<S: SyncConfigStorage + ?Sized>(storage: &mut S) -> SyncProviderConfig {
    read_json_value(storage, SYNC_CONFIG_STORAGE_KEY)
        .as_ref()
        .map_or_else(SyncProviderConfig::default, normalize_config)
}

/// `saveSyncConfig`: writes exactly the four normalized fields and emits the config-changed notification.
pub fn save_sync_config<S: SyncConfigStorage + ?Sized>(storage: &mut S, config: &SyncProviderConfig) {
    let normalized = normalized_config_for_storage(config);
    storage.write_key(SYNC_CONFIG_STORAGE_KEY, &serde_json::to_string(&normalized).unwrap_or_default());
    storage.notify_sync_config_changed();
}

pub fn sync_config_is_configured<S: SyncConfigStorage + ?Sized>(storage: &mut S) -> bool {
    let config = get_sync_config(storage);
    is_sync_configured(&config)
}

/// `getSyncStatus` for valid upstream status rows; malformed or type-incompatible rows fall back to idle.
pub fn get_sync_status<S: SyncConfigStorage + ?Sized>(storage: &mut S) -> SyncRuntimeStatus {
    read_json_value(storage, SYNC_STATUS_STORAGE_KEY)
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// `setSyncStatus`: shallow-merge patch semantics, including explicit null assignment.
pub fn set_sync_status<S: SyncConfigStorage + ?Sized>(storage: &mut S, patch: &SyncRuntimeStatusPatch) {
    let current = get_sync_status(storage);
    let next = SyncRuntimeStatus {
        state: patch.state.unwrap_or(current.state),
        last_sync_at: patch.last_sync_at.clone().unwrap_or(current.last_sync_at),
        last_error: patch.last_error.clone().unwrap_or(current.last_error),
    };
    storage.write_key(SYNC_STATUS_STORAGE_KEY, &serde_json::to_string(&next).unwrap_or_default());
    storage.notify_sync_status_changed();
}
