use crate::source_adapter_kit::{source_adapter_collection, source_adapter_song, source_list};
use serde_json::{Map, Value, json};

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Array(_) | Value::Object(_) => "[object Object]".into(),
    }
}

pub fn project_folium_explore_item(provider_id: &str, value: &Value) -> Option<Value> {
    let item = value.as_object()?;
    let mut extra = Map::new();
    if let Some(wide) = item.get("wideCoverUrl").and_then(Value::as_str) { extra.insert("wideCoverUrl".into(), json!(wide)); }
    if let Some(subtitle) = item.get("subtitle").and_then(Value::as_str) { extra.insert("subtitle".into(), json!(subtitle)); }
    if item.get("kind") == Some(&json!("song")) {
        let song = source_adapter_song(provider_id, item.get("song")?)?;
        let mut out = Map::new();
        out.insert("kind".into(), json!("song"));
        out.insert("song".into(), song);
        out.append(&mut extra);
        return Some(Value::Object(out));
    }
    if item.get("kind") == Some(&json!("collection")) {
        let collection = source_adapter_collection(provider_id, item.get("collection")?)?;
        let mut out = Map::new();
        out.insert("kind".into(), json!("collection"));
        out.insert("collection".into(), collection);
        if item.get("isMix") == Some(&Value::Bool(true)) { out.insert("isMix".into(), json!(true)); }
        out.append(&mut extra);
        return Some(Value::Object(out));
    }
    None
}

pub fn project_folium_explore_items(provider_id: &str, value: &Value) -> Vec<Value> {
    source_list(value).iter().filter_map(|item| project_folium_explore_item(provider_id, item)).collect()
}

pub fn project_folium_explore_feed(provider_id: &str, value: &Value, mut now: impl FnMut(&Value, &str) -> String) -> Value {
    let page = value.as_object().cloned().unwrap_or_default();
    let mut sections = Vec::new();
    for section_value in page.get("sections").map(source_list).unwrap_or_default() {
        let Some(section) = section_value.as_object() else { continue };
        let mut out = Map::new();
        out.insert("id".into(), json!(js_string(section.get("id").unwrap_or(&Value::Null))));
        out.insert("title".into(), json!(now(section.get("title").unwrap_or(&Value::Null), "explore.section.title")));
        out.insert("items".into(), json!(project_folium_explore_items(provider_id, section.get("items").unwrap_or(&Value::Null))));
        if let Some(cursor) = section.get("moreCursor").and_then(Value::as_str) { out.insert("moreCursor".into(), json!(cursor)); }
        if section.get("changesWithRead") == Some(&Value::Bool(true)) { out.insert("changesWithRead".into(), json!(true)); }
        sections.push(Value::Object(out));
    }
    let mut out = Map::new();
    out.insert("sections".into(), Value::Array(sections));
    if let Some(cursor) = page.get("nextCursor").and_then(Value::as_str) { out.insert("nextCursor".into(), json!(cursor)); }
    if page.get("refreshReadsAnew") == Some(&Value::Bool(true)) { out.insert("refreshReadsAnew".into(), json!(true)); }
    Value::Object(out)
}

pub fn project_folium_explore_section_page(provider_id: &str, value: &Value) -> Value {
    let page = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    out.insert("items".into(), json!(project_folium_explore_items(provider_id, page.get("items").unwrap_or(&Value::Null))));
    if let Some(cursor) = page.get("moreCursor").and_then(Value::as_str) { out.insert("moreCursor".into(), json!(cursor)); }
    Value::Object(out)
}

pub fn project_folium_songs_shown_as(provider_id: &str, value: &Value) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    for (id, value) in answer {
        out.insert(id, if value.is_null() { Value::Null } else { source_adapter_song(provider_id, &value).unwrap_or(Value::Null) });
    }
    Value::Object(out)
}
