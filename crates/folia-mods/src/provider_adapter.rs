use crate::playback_adapter::folium_item_kinds;
use crate::source_adapter_parts::FoliumSourceParts;
use crate::source_dtos::{is_folium_source_song, to_host_song};
use serde_json::{Map, Value, json};

pub fn project_folium_provider_availability(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Value {
    let empty = Map::new();
    let answer = value.as_object().unwrap_or(&empty);
    let mut out = Map::new();
    out.insert("configured".into(), json!(answer.get("configured") != Some(&Value::Bool(false))));
    if matches!(answer.get("reason").and_then(Value::as_str), Some("not-configured" | "runtime-unavailable")) {
        out.insert("reason".into(), answer["reason"].clone());
    }
    if let Some(message) = answer.get("message") {
        if let Some(message) = key(message,"availability.message") { out.insert("messageKey".into(),json!(message)); }
    }
    Value::Object(out)
}

pub fn folium_provider_mark(def: &Value) -> Option<Value> {
    let mark = def.get("mark")?.as_object()?;
    let letter = mark.get("letter").and_then(Value::as_str)?;
    let color = mark.get("color").and_then(Value::as_str)?;
    Some(json!({"letter":letter,"color":color}))
}

pub fn normalize_folium_provider_song(provider_id: &str, raw: &Value) -> Result<Value, String> {
    if raw.pointer("/sourceRef/kind").and_then(Value::as_str)==Some("online") && raw.pointer("/sourceRef/providerId").and_then(Value::as_str)==Some(provider_id) {
        return Ok(raw.clone());
    }
    if is_folium_source_song(raw) { return Ok(to_host_song(provider_id,raw)); }
    Err(format!("{provider_id}: cannot normalize song"))
}

pub fn folium_provider_names(host_id:&str,def:&Value,mut now:impl FnMut(&Value,&str)->String)->Value {
    let empty=Value::Null;
    let display=def.get("displayName").unwrap_or(&empty);
    let short=match def.get("shortName") { Some(Value::Null)|None=>display, Some(value)=>value };
    let display_text = now(display, "displayName");
    let short_text = now(short, "shortName");
    json!({
        "displayName":if display_text.is_empty(){host_id.to_owned()}else{display_text},
        "shortName":if short_text.is_empty(){host_id.to_owned()}else{short_text},
    })
}

pub fn folium_first_external_player(routes:&[String])->&'static str {
    if routes.iter().find(|route|route.as_str()!="audio").is_some_and(|route|route=="surface") { "surface" } else { "external" }
}

/// Object-member presence plan of buildFoliumSourceProvider; member bodies are injected host capabilities.
pub fn plan_folium_provider_presence(parts:&FoliumSourceParts,def:&Value,short_name_key:bool,has_availability:bool,has_describe_failure:bool,has_page_url:bool)->Vec<String> {
    let mut keys=vec!["capabilities".into(),"displayName".into(),"id".into(),"normalizeSong".into(),"shortName".into(),"watch".into()];
    if short_name_key { keys.push("shortNameKey".into()) }
    if folium_provider_mark(def).is_some() { keys.push("mark".into()) }
    if has_availability { keys.push("getAvailability".into()) }
    if has_describe_failure { keys.push("describeFailure".into()) }
    if has_page_url { keys.push("getSongPageUrl".into()) }
    if parts.get("search").is_some() { keys.push("search".into()) }
    if parts.get("songs").is_some()||parts.get("audio").is_some() { keys.push("playback".into()) }
    if parts.get("external").is_some()||parts.get("surface").is_some() { keys.push("externalPlayback".into()) }
    if !parts.routes.is_empty() { keys.push("routeOf".into()) }
    if folium_item_kinds(def.get("itemKinds").unwrap_or(&Value::Null)).is_some() { keys.push("itemKinds".into()) }
    if parts.get("reports").is_some() { keys.push("playbackReports".into()) }
    if parts.get("lyrics").is_some() { keys.push("lyrics".into()) }
    if parts.get("auth").is_some() { keys.push("auth".into()) }
    if parts.get("library").is_some() { keys.push("library".into()) }
    if parts.get("catalog").is_some() { keys.push("catalog".into()) }
    if parts.get("recommendations").is_some() { keys.push("recommendations".into()) }
    if parts.get("explore").is_some() { keys.push("explore".into()) }
    if parts.get("mutations").is_some() { keys.push("mutations".into()) }
    if parts.get("raw").is_some() { keys.push("raw".into()) }
    keys.sort();
    keys
}
