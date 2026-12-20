use serde_json::{Map, Value, json};

pub const SNAPSHOT_VERSION: u64 = 1;
pub const SNAPSHOT_CACHE_NAME: &str = "user_home_snapshot";

pub fn get_provider_account_snapshot_cache_key(provider_id: &str) -> String {
    crate::get_provider_cache_key(provider_id, SNAPSHOT_CACHE_NAME)
}

fn usable_media_id(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty()) || value.as_f64().is_some_and(|number| number.is_finite())
}

pub fn normalize_provider_account_snapshot(cached: &Value) -> Option<Value> {
    let object = cached.as_object()?;
    if object.get("version").and_then(Value::as_u64) != Some(SNAPSHOT_VERSION) || !object.contains_key("user") {
        return None;
    }
    if !object.get("collections").is_some_and(Value::is_array)
        || !object.get("likedSongIds").is_some_and(Value::is_array)
    {
        return None;
    }
    let mut snapshot = Map::new();
    for (key, value) in object {
        if key == "likedSongFileIds" {
            continue;
        }
        if key == "likedSongIds" {
            let ids = value.as_array()?.iter().filter(|id| usable_media_id(id)).cloned().collect();
            snapshot.insert(key.clone(), Value::Array(ids));
        } else {
            snapshot.insert(key.clone(), value.clone());
        }
    }
    Some(Value::Object(snapshot))
}

pub fn make_provider_account_snapshot(snapshot_fields: &Value, saved_at: impl Into<Value>) -> Value {
    let mut result = Map::new();
    result.insert("version".to_owned(), json!(SNAPSHOT_VERSION));
    result.insert("savedAt".to_owned(), saved_at.into());
    if let Some(fields) = snapshot_fields.as_object() {
        for (key, value) in fields {
            result.insert(key.clone(), value.clone());
        }
    }
    Value::Object(result)
}
