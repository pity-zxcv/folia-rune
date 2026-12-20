use crate::source_dtos::{is_folium_source_song, to_host_collection, to_host_song};
use serde_json::Value;

pub fn source_record(value: &Value) -> bool { value.is_object() }

pub fn source_text_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Number(value) if value.as_f64().is_some_and(f64::is_finite) => value.to_string(),
        _ => String::new(),
    }
}

pub fn source_optional_text(value: &Value) -> Option<String> {
    value.as_str().filter(|value| !value.is_empty()).map(str::to_owned)
}

pub fn source_finite(value: &Value) -> Option<f64> { value.as_f64().filter(|value| value.is_finite()) }

pub fn source_list(value: &Value) -> Vec<Value> { value.as_array().cloned().unwrap_or_default() }

/// Memoizes the last conversion by caller-supplied object identity, the Rust representation of JavaScript `!==`.
pub fn source_last_of_with_identity(mut convert: impl FnMut(&Value) -> Value) -> impl FnMut(u64, &Value) -> Value {
    let mut last_identity = None;
    let mut last_value = Value::Null;
    let mut known = false;
    move |identity, value| {
        if !known || Some(identity) != last_identity {
            last_value = convert(value);
            last_identity = Some(identity);
            known = true;
        }
        last_value.clone()
    }
}

pub fn source_adapter_song(provider_id: &str, value: &Value) -> Option<Value> {
    is_folium_source_song(value).then(|| to_host_song(provider_id, value))
}

pub fn source_adapter_songs(provider_id: &str, value: &Value) -> Vec<Value> {
    source_list(value).iter().filter_map(|entry| source_adapter_song(provider_id, entry)).collect()
}

pub fn source_adapter_collection(provider_id: &str, value: &Value) -> Option<Value> {
    (source_record(value) && value.get("id").is_some_and(Value::is_string)).then(|| to_host_collection(provider_id, value))
}

pub fn source_adapter_collections(provider_id: &str, value: &Value) -> Vec<Value> {
    source_list(value).iter().filter_map(|entry| source_adapter_collection(provider_id, entry)).collect()
}

/// Text delegation with key/now lookups injected because locale lookup is a host capability.
pub fn source_adapter_key(value: &Value, field: &str, is_text: bool, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Option<String> {
    is_text.then(|| key(value, field)).flatten()
}

pub fn source_adapter_now(value: &Value, field: &str, is_text: bool, mut now: impl FnMut(&Value, &str) -> String) -> String {
    if is_text { now(value, field) } else { String::new() }
}

pub fn source_adapter_label_of(
    value: &Value,
    field: &str,
    is_text: bool,
    key: impl FnMut(&Value, &str) -> Option<String>,
    now: impl FnMut(&Value, &str) -> String,
) -> Value {
    serde_json::json!({
        "labelKey":source_adapter_key(value,field,is_text,key).unwrap_or_default(),
        "labelFallback":source_adapter_now(value,field,is_text,now),
    })
}
