use crate::source_adapter_kit::{source_adapter_collection, source_adapter_collections, source_finite, source_list, source_text_value};
use serde_json::{Map, Value, json};

pub fn project_folium_liked_song_ids(value: &Value) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    json!({
        "ids":answer.get("ids").map(source_list).unwrap_or_default().iter().map(source_text_value).filter(|id|!id.is_empty()).collect::<Vec<_>>(),
        "whole":answer.get("whole")==Some(&Value::Bool(true)),
    })
}

pub fn project_folium_liked_song_count(value: &Value) -> Value {
    source_finite(value).map(|number| json!(number)).unwrap_or(Value::Null)
}

pub fn project_folium_are_songs_liked(value: &Value) -> Value {
    let mut out = Map::new();
    if let Some(answer) = value.as_object() {
        for (id,liked) in answer {
            if liked.is_boolean() { out.insert(id.clone(),liked.clone()); }
        }
    }
    Value::Object(out)
}

pub fn project_folium_cloud_collection(provider_id: &str, value: &Value) -> Value {
    source_adapter_collection(provider_id,value).unwrap_or(Value::Null)
}

pub fn project_folium_rank_collections(provider_id: &str, value: &Value) -> Vec<Value> {
    source_adapter_collections(provider_id,value)
}

pub fn folium_create_playlist_result(provider_id: &str, value: &Value) -> Result<Value, Value> {
    source_adapter_collection(provider_id,value).ok_or_else(|| json!({
        "code":"invalid-response",
        "message":"createPlaylist answered no playlist",
        "providerId":provider_id,
    }))
}
