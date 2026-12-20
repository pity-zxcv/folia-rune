use crate::source_adapter_kit::{source_adapter_song, source_adapter_songs, source_finite, source_list, source_text_value};
use serde_json::{Map, Value, json};

fn text(value: Option<&Value>) -> String { value.map(source_text_value).unwrap_or_default() }
fn keywords(entry: &Map<String, Value>) -> Vec<String> {
    entry.get("keywords").map(source_list).unwrap_or_default().iter().map(source_text_value).filter(|value| !value.is_empty()).collect()
}
fn label_of(value: Option<&Value>, field: &str, mut key: impl FnMut(&Value, &str) -> Option<String>, mut now: impl FnMut(&Value, &str) -> String) -> Value {
    let empty = Value::Null;
    let value = value.unwrap_or(&empty);
    json!({"labelKey":key(value,field).unwrap_or_default(),"labelFallback":now(value,field)})
}

pub fn project_folium_fm_catalog(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>, mut now: impl FnMut(&Value, &str) -> String) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    if let Some(name) = answer.get("name") { out.insert("name".into(), label_of(Some(name), "fmCatalog.name", &mut key, &mut now)); }
    let mut modes = Vec::new();
    for item in answer.get("modes").map(source_list).unwrap_or_default() {
        let Some(mode) = item.as_object() else { continue };
        let id = text(mode.get("id"));
        if !matches!(id.as_str(), "DEFAULT" | "FAMILIAR" | "EXPLORE" | "SCENE_RCMD" | "PUZZLE_MODE_RCMD") { continue }
        let mut row = label_of(mode.get("label"), "fmCatalog.mode", &mut key, &mut now).as_object().cloned().unwrap_or_default();
        let mut ordered = Map::new();
        ordered.insert("id".into(), json!(id));
        ordered.append(&mut row);
        ordered.insert("keywords".into(), json!(keywords(mode)));
        modes.push(Value::Object(ordered));
    }
    let mut scenes = Vec::new();
    for item in answer.get("scenes").map(source_list).unwrap_or_default() {
        let Some(scene) = item.as_object() else { continue };
        let mut row = Map::new();
        row.insert("id".into(), json!(text(scene.get("id"))));
        row.insert("category".into(), json!(text(scene.get("category"))));
        row.append(&mut label_of(scene.get("label"), "fmCatalog.scene", &mut key, &mut now).as_object().cloned().unwrap_or_default());
        row.insert("keywords".into(), json!(keywords(scene)));
        scenes.push(Value::Object(row));
    }
    let mut categories = Vec::new();
    for item in answer.get("categories").map(source_list).unwrap_or_default() {
        let Some(category) = item.as_object() else { continue };
        let mut row = Map::new();
        row.insert("id".into(), json!(text(category.get("id"))));
        row.append(&mut label_of(category.get("label"), "fmCatalog.category", &mut key, &mut now).as_object().cloned().unwrap_or_default());
        categories.push(Value::Object(row));
    }
    out.insert("modes".into(), Value::Array(modes));
    out.insert("scenes".into(), Value::Array(scenes));
    out.insert("categories".into(), Value::Array(categories));
    Value::Object(out)
}

pub fn project_folium_history_entries(value: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for item in source_list(value) {
        let Some(entry) = item.as_object() else { continue };
        let mut row = Map::new();
        row.insert("id".into(), json!(text(entry.get("id"))));
        row.insert("label".into(), json!(text(entry.get("label"))));
        if let Some(data) = entry.get("data").and_then(Value::as_object) { row.insert("providerData".into(), Value::Object(data.clone())); }
        out.push(Value::Object(row));
    }
    out
}

pub fn project_folium_history_dates(value: &Value) -> Vec<String> {
    source_list(value).iter().map(source_text_value).filter(|value| !value.is_empty()).collect()
}

pub fn project_folium_dislike_answer(provider_id: &str, value: &Value) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    if let Some(replacement) = answer.get("replacement").and_then(|value| source_adapter_song(provider_id, value)) { out.insert("replacement".into(), replacement); }
    if answer.get("limitReached") == Some(&Value::Bool(true)) { out.insert("limitReached".into(), json!(true)); }
    if answer.get("removed") == Some(&Value::Bool(true)) { out.insert("removed".into(), json!(true)); }
    Value::Object(out)
}

pub fn project_folium_daily_style_groups(value: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for item in source_list(value) {
        let Some(group) = item.as_object() else { continue };
        let tags = group.get("tags").map(source_list).unwrap_or_default().iter().filter_map(|tag| {
            tag.as_object().map(|tag| json!({"id":text(tag.get("id")),"name":text(tag.get("name"))}))
        }).collect::<Vec<_>>();
        out.push(json!({"id":text(group.get("id")),"name":text(group.get("name")),"tags":tags}));
    }
    out
}

pub fn project_folium_daily_style_songs(provider_id: &str, value: &Value) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    let selection = answer.get("selection").and_then(Value::as_object).map(|selection| {
        json!({"groupId":text(selection.get("groupId")),"tagIds":selection.get("tagIds").map(source_list).unwrap_or_default().iter().map(source_text_value).collect::<Vec<_>>()})
    }).unwrap_or(Value::Null);
    json!({"songs":source_adapter_songs(provider_id,answer.get("songs").unwrap_or(&Value::Null)),"selection":selection})
}

pub fn project_folium_recommendation_preference(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>, mut now: impl FnMut(&Value, &str) -> String) -> Option<Value> {
    let item = value.as_object()?;
    if item.get("kind") == Some(&json!("choice")) {
        let options = item.get("options").map(source_list).unwrap_or_default().iter().filter_map(|option| {
            option.as_object().map(|option| json!({"value":text(option.get("value")),"label":label_of(option.get("label"),"preference.option",&mut key,&mut now)}))
        }).collect::<Vec<_>>();
        return Some(json!({"kind":"choice","key":text(item.get("key")),"label":label_of(item.get("label"),"preference.label",&mut key,&mut now),"options":options,"value":text(item.get("value")),"defaultValue":text(item.get("defaultValue"))}));
    }
    if item.get("kind") == Some(&json!("ratio")) {
        let (Some(min),Some(max),Some(default),Some(current))=(source_finite(item.get("min").unwrap_or(&Value::Null)),source_finite(item.get("max").unwrap_or(&Value::Null)),source_finite(item.get("defaultValue").unwrap_or(&Value::Null)),source_finite(item.get("value").unwrap_or(&Value::Null))) else { return None };
        let mut out=json!({"kind":"ratio","key":text(item.get("key")),"label":label_of(item.get("label"),"preference.label",&mut key,&mut now),"min":min,"max":max,"defaultValue":default,"value":current});
        if let Some(snap)=source_finite(item.get("snapWithin").unwrap_or(&Value::Null)) { out["snapWithin"]=json!(snap); }
        return Some(out);
    }
    None
}

pub fn project_folium_recommendation_preferences(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>, mut now: impl FnMut(&Value, &str) -> String) -> Value {
    let answer = value.as_object().cloned().unwrap_or_default();
    let items = answer.get("items").map(source_list).unwrap_or_default().iter().filter_map(|item| project_folium_recommendation_preference(item,&mut key,&mut now)).collect::<Vec<_>>();
    let mut out = Map::new();
    out.insert("items".into(), Value::Array(items));
    if let Some(note) = answer.get("note") { out.insert("note".into(), label_of(Some(note),"preferences.note",&mut key,&mut now)); }
    Value::Object(out)
}

pub fn project_folium_save_preferences_answer(value: &Value) -> Value {
    json!({"confirmed":value.as_object().and_then(|answer|answer.get("confirmed"))==Some(&Value::Bool(true))})
}
