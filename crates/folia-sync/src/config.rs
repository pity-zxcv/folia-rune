use serde_json::Value;

use crate::types::{SYNC_PROVIDER, SyncProviderConfig};

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(v)) => *v,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|v| v != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// Applies the same normalization as `getSyncConfig` after localStorage JSON parsing.
pub fn normalize_config(stored: &Value) -> SyncProviderConfig {
    let object = stored.as_object();
    let get = |key: &str| object.and_then(|object| object.get(key));
    SyncProviderConfig {
        provider: SYNC_PROVIDER.to_owned(),
        enabled: js_truthy(get("enabled")),
        worker_base_url: get("workerBaseUrl").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
        auth_token: get("authToken").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
    }
}

/// The exact object shape written by `saveSyncConfig`: token/URL trimmed and trailing slashes removed.
pub fn normalized_config_for_storage(config: &SyncProviderConfig) -> SyncProviderConfig {
    SyncProviderConfig {
        provider: SYNC_PROVIDER.to_owned(),
        enabled: config.enabled,
        worker_base_url: config.worker_base_url.trim().trim_end_matches('/').to_owned(),
        auth_token: config.auth_token.trim().to_owned(),
    }
}

pub fn is_sync_configured(config: &SyncProviderConfig) -> bool {
    config.enabled && !config.worker_base_url.is_empty() && !config.auth_token.is_empty()
}
