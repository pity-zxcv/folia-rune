// User-owned sync server configuration persistence decisions.

use serde_json::{Map, Value, json};

pub const SYNC_PROVIDER: &str = "sync-server";
pub const SYNC_CONFIG_STORAGE_KEY: &str = "folia_sync_config_v1";
pub const SYNC_STATUS_STORAGE_KEY: &str = "folia_sync_status_v1";
pub const SYNC_CONFIG_EVENT: &str = "folia-sync-config-changed";
pub const SYNC_STATUS_EVENT: &str = "folia-sync-status-changed";

fn read_json(read_storage: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<Value> {
    read_storage(key).and_then(|stored| serde_json::from_str(&stored).ok())
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) | Some(Value::Bool(true)) => true,
    }
}

fn default_config() -> Map<String, Value> {
    let mut object = Map::new();
    object.insert("provider".into(), json!(SYNC_PROVIDER));
    object.insert("enabled".into(), json!(false));
    object.insert("workerBaseUrl".into(), json!(""));
    object.insert("authToken".into(), json!(""));
    object
}

pub fn get_sync_config(read_storage: impl Fn(&str) -> Option<String>) -> Value {
    let stored = read_json(&read_storage, SYNC_CONFIG_STORAGE_KEY).unwrap_or_else(|| json!({}));
    let mut object = default_config();
    if let Value::Object(stored_object) = &stored {
        for (key, value) in stored_object {
            object.insert(key.clone(), value.clone());
        }
    }
    object.insert("provider".into(), json!(SYNC_PROVIDER));
    object.insert(
        "workerBaseUrl".into(),
        stored.get("workerBaseUrl").and_then(Value::as_str).map(|value| json!(value.trim())).unwrap_or(json!("")),
    );
    object.insert(
        "authToken".into(),
        stored.get("authToken").and_then(Value::as_str).map(|value| json!(value.trim())).unwrap_or(json!("")),
    );
    object.insert("enabled".into(), json!(truthy(stored.get("enabled"))));
    Value::Object(object)
}

fn trim_end_slashes(value: &str) -> &str {
    value.trim_end_matches('/')
}

pub fn save_sync_config(config: &Value, write_storage: impl Fn(&str, &str), emit_event: impl Fn(&str)) {
    let object = json!({
        "provider": SYNC_PROVIDER,
        "enabled": truthy(config.get("enabled")),
        "workerBaseUrl": trim_end_slashes(config.get("workerBaseUrl").and_then(Value::as_str).unwrap_or("").trim()),
        "authToken": config.get("authToken").and_then(Value::as_str).unwrap_or("").trim(),
    });
    write_storage(SYNC_CONFIG_STORAGE_KEY, &serde_json::to_string(&object).unwrap());
    emit_event(SYNC_CONFIG_EVENT);
}

pub fn is_sync_configured(config: &Value) -> bool {
    truthy(config.get("enabled")) && truthy(config.get("workerBaseUrl")) && truthy(config.get("authToken"))
}

pub fn get_sync_status(read_storage: impl Fn(&str) -> Option<String>) -> Value {
    read_json(&read_storage, SYNC_STATUS_STORAGE_KEY)
        .unwrap_or_else(|| json!({"state":"idle","lastSyncAt":null,"lastError":null}))
}

pub fn set_sync_status(
    patch: &Value,
    read_storage: impl Fn(&str) -> Option<String>,
    write_storage: impl Fn(&str, &str),
    emit_event: impl Fn(&str),
) {
    let current = get_sync_status(&read_storage);
    let mut object = current.as_object().cloned().unwrap_or_else(Map::new);
    if let Value::Object(patch) = patch {
        for (key, value) in patch {
            object.insert(key.clone(), value.clone());
        }
    }
    write_storage(SYNC_STATUS_STORAGE_KEY, &serde_json::to_string(&Value::Object(object)).unwrap());
    emit_event(SYNC_STATUS_EVENT);
}
