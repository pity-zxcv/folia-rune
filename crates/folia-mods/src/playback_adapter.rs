use crate::source_adapter_kit::{source_adapter_song, source_finite, source_list};
use serde_json::{Map, Value, json};

pub fn project_folium_song_availability(value: &Value, mut now: impl FnMut(&Value, &str) -> String) -> Value {
    let empty = Map::new();
    let found = value.as_object().unwrap_or(&empty);
    let state = match found.get("state").and_then(Value::as_str) {
        Some("playable") => "playable",
        Some("unavailable") => "unavailable",
        _ => "unknown",
    };
    let mut out = Map::new();
    out.insert("state".into(), json!(state));
    if matches!(found.get("reason").and_then(Value::as_str), Some("taken-down" | "restricted")) {
        out.insert("reason".into(), found["reason"].clone());
    }
    if let Some(label) = found.get("label") { out.insert("label".into(), json!(now(label,"availability.label"))); }
    Value::Object(out)
}

pub fn project_folium_audio_source(value: &Value, fallback_quality: &str, fetched_at: f64) -> Option<Value> {
    let found = value.as_object()?;
    let url = found.get("url").and_then(Value::as_str).filter(|url| !url.is_empty())?;
    let quality = found.get("quality").and_then(Value::as_str).filter(|quality| matches!(*quality,"standard"|"high"|"ultra"|"lossless"|"hires")).unwrap_or(fallback_quality);
    let mut out = Map::new();
    out.insert("url".into(),json!(url));
    out.insert("fetchedAt".into(),json!(fetched_at));
    out.insert("quality".into(),json!(quality));
    if let Some(expires)=source_finite(found.get("expiresAt").unwrap_or(&Value::Null)) { out.insert("expiresAt".into(),json!(expires)); }
    if let Some(replay)=found.get("replayGain").and_then(Value::as_object) { out.insert("replayGain".into(),Value::Object(replay.clone())); }
    if found.get("preview")==Some(&Value::Bool(true)) { out.insert("preview".into(),json!(true)); }
    if let Some(clip)=source_finite(found.get("clipStartMs").unwrap_or(&Value::Null)) { out.insert("clipStartMs".into(),json!(clip)); }
    Some(Value::Object(out))
}

pub fn project_folium_replacement(provider_id: &str, value: &Value, mut now: impl FnMut(&Value, &str) -> String) -> Option<Value> {
    let answer = value.as_object()?;
    let replacement = answer.get("song").and_then(|song| source_adapter_song(provider_id,song))?;
    let mut out = Map::new();
    out.insert("song".into(),replacement);
    if let Some(label)=answer.get("label") { out.insert("label".into(),json!(now(label,"replacement.label"))); }
    Some(Value::Object(out))
}

pub fn folium_route_of_answer(routes: &[String], answer: Option<&str>) -> Option<String> {
    let first = routes.first()?;
    answer.filter(|answer| routes.iter().any(|route| route == answer)).map(str::to_owned).or_else(|| Some(first.clone()))
}

pub fn folium_item_kinds(value: &Value) -> Option<Value> {
    let kinds = value.as_object()?;
    let mut out = Map::new();
    for (kind,traits) in kinds {
        let Some(found)=traits.as_object() else { continue };
        if kind.is_empty() || kind=="song" { continue }
        let mut row=Map::new();
        if matches!(found.get("lyrics").and_then(Value::as_str),Some("none"|"own"|"match")) { row.insert("lyrics".into(),found["lyrics"].clone()); }
        if let Some(likable)=found.get("likable").and_then(Value::as_bool) { row.insert("likable".into(),json!(likable)); }
        if let Some(reported)=found.get("reported").and_then(Value::as_bool) { row.insert("reported".into(),json!(reported)); }
        out.insert(kind.clone(),Value::Object(row));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// Synchronous host-side model of the two-player dispatch state machine; actual player I/O is injected.
pub trait FoliumDispatchPlayer {
    fn can_play(&mut self, song: &Value) -> bool;
    fn prepare_next(&mut self, song: &Value);
    fn is_prepared(&mut self, song: &Value) -> bool;
    fn play(&mut self, song: &Value, start_sec: f64);
    fn adopt(&mut self, song: &Value);
    fn pause(&mut self);
    fn resume(&mut self);
    fn seek(&mut self, seconds: f64);
    fn set_volume(&mut self, volume: f64);
    fn set_repeat_one(&mut self, enabled: bool);
    fn status(&mut self, song: &Value);
}

pub struct FoliumExternalDispatch<'a> {
    pub external: &'a mut dyn FoliumDispatchPlayer,
    pub surface: &'a mut dyn FoliumDispatchPlayer,
    pub current_surface: bool,
}

impl<'a> FoliumExternalDispatch<'a> {
    pub fn new(external:&'a mut dyn FoliumDispatchPlayer,surface:&'a mut dyn FoliumDispatchPlayer,first:&str)->Self {
        Self{external,surface,current_surface:first=="surface"}
    }
    fn target_is_surface(&self,song:&Value,route:impl Fn(&Value)->String)->bool { route(song)=="surface" }
    fn target<'b>(&'b mut self,surface:bool)->&'b mut dyn FoliumDispatchPlayer { if surface { self.surface } else { self.external } }
    fn current(&mut self)->&mut dyn FoliumDispatchPlayer { if self.current_surface { self.surface } else { self.external } }
    pub fn can_play(&mut self,song:&Value,route:impl Fn(&Value)->String)->bool { self.target(self.target_is_surface(song,route)).can_play(song) }
    pub fn prepare_next(&mut self,song:&Value,route:impl Fn(&Value)->String) { self.target(self.target_is_surface(song,route)).prepare_next(song) }
    pub fn is_prepared(&mut self,song:&Value,route:impl Fn(&Value)->String)->bool { self.target(self.target_is_surface(song,route)).is_prepared(song) }
    pub fn play(&mut self,song:&Value,start_sec:f64,route:impl Fn(&Value)->String) {
        let target_surface=self.target_is_surface(song,route);
        if self.current_surface != target_surface { self.current().pause(); }
        self.current_surface=target_surface;
        self.current().play(song,start_sec);
    }
    pub fn adopt(&mut self,song:&Value,route:impl Fn(&Value)->String) {
        self.current_surface=self.target_is_surface(song,route);
        self.current().adopt(song);
    }
    pub fn pause(&mut self) { self.current().pause() }
    pub fn resume(&mut self) { self.current().resume() }
    pub fn seek(&mut self,seconds:f64) { self.current().seek(seconds) }
    pub fn set_volume(&mut self,volume:f64) { self.current().set_volume(volume) }
    pub fn set_repeat_one(&mut self,enabled:bool) { self.current().set_repeat_one(enabled) }
    pub fn status(&mut self,song:&Value,route:impl Fn(&Value)->String) { self.target(self.target_is_surface(song,route)).status(song) }
}

pub fn folium_counterpart_sources(value: Option<&Value>) -> Option<Vec<String>> {
    value?.as_array().map(|items| items.iter().filter_map(|id| id.as_str().filter(|id| !id.is_empty()).map(str::to_owned)).collect())
}

pub fn folium_song_details_answer(value: &Value, provider_id: &str, count: usize) -> Vec<Value> {
    let answer = source_list(value);
    (0..count).map(|index| answer.get(index).and_then(|song| source_adapter_song(provider_id,song)).unwrap_or(Value::Null)).collect()
}
