//! Pure AMLL DB search-candidate mapping from `amllDbCandidates.ts`.

use serde_json::{Value, json};
use std::collections::HashSet;

fn strip_title_suffix(title: &str) -> String {
    let pattern = regex::Regex::new(r"(?:\s*[\(\[（【][^\)\]）】]*[\)\]）】])+\s*$").unwrap();
    let stripped = pattern.replace(title, "").trim().to_string();
    if stripped.is_empty() { title.to_string() } else { stripped }
}

pub fn build_amll_db_search_queries(query: &str) -> Vec<Value> {
    let separator = regex::Regex::new(r"\s+-\s+").unwrap();
    let artist_separator = regex::Regex::new(r"(?i)\s*[,，、&]\s*|\s+(?:feat\.?|ft\.?)\s+").unwrap();
    let parts: Vec<String> = separator.split(query).map(str::trim).filter(|part| !part.is_empty()).map(str::to_string).collect();
    if parts.is_empty() { return Vec::new(); }
    if parts.len() == 1 {
        return vec![json!({"musicName":parts[0]}), json!({"q":parts[0]})];
    }
    let music_name = &parts[0];
    let artist = &parts[1];
    let base_name = strip_title_suffix(music_name);
    let artist_name = artist_separator.split(artist).next().unwrap_or("").trim();
    let mut queries = Vec::new();
    if !artist_name.is_empty() { queries.push(json!({"musicName":music_name,"artistName":artist_name})); }
    if !artist_name.is_empty() && base_name != *music_name { queries.push(json!({"musicName":base_name,"artistName":artist_name})); }
    queries.push(json!({"musicName":base_name}));
    queries
}

fn to_media_id(value: &str) -> Value {
    if value.chars().all(|ch| ch.is_ascii_digit()) && !value.is_empty() {
        if let Ok(number) = value.parse::<f64>() {
            if number.is_finite() && number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0 {
                return json!(number as i64);
            }
        }
    }
    json!(value)
}

pub fn to_amll_db_song_result(item: &Value) -> Value {
    let ncm_id = item.get("ncmMusicIds").and_then(Value::as_array).and_then(|ids| ids.first()).and_then(Value::as_str);
    let qq_id = item.get("qqMusicIds").and_then(Value::as_array).and_then(|ids| ids.first()).and_then(Value::as_str);
    let (platform, platform_id) = if let Some(id) = ncm_id { ("ncm", id) } else if let Some(id) = qq_id { ("qq", id) } else { return Value::Null };
    if platform_id.is_empty() { return Value::Null; }
    let id = to_media_id(platform_id);
    let name = item.get("musicNames").and_then(Value::as_array).and_then(|names| names.first()).and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or("Unknown Song");
    let artists = item.get("artistNames").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate().map(|(index, name)| json!({"id":index,"name":name})).collect::<Vec<_>>();
    let album = item.get("albumNames").and_then(Value::as_array).and_then(|names| names.first()).cloned().unwrap_or(json!(""));
    let mut out = json!({
        "id": id,
        "name": name,
        "artists": artists,
        "album": {"id":0,"name":album},
        "durationMs": 0,
        "amllDbPlatform": platform,
    });
    if platform == "qq" && id.is_string() { out["qqMid"] = id.clone(); }
    out
}

pub fn to_amll_db_song_results(items: &[Value]) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for item in items {
        let result = to_amll_db_song_result(item);
        if result.is_null() { continue; }
        let mut keys = Vec::new();
        for (platform, field) in [("ncm", "ncmMusicIds"), ("qq", "qqMusicIds")] {
            for id in item.get(field).and_then(Value::as_array).cloned().unwrap_or_default() {
                if let Some(id) = id.as_str() { keys.push(format!("{platform}:{id}")); }
            }
        }
        if keys.iter().any(|key| seen.contains(key)) { continue; }
        for key in keys { seen.insert(key); }
        results.push(result);
    }
    results
}

pub fn resolve_lyric_seek_media_time(lyric_time_sec: f64, media_time_sec: f64, lyric_clock_sec: f64, duration_sec: f64) -> Option<f64> {
    let lyric_lead_sec = lyric_clock_sec - media_time_sec;
    let target = lyric_time_sec - lyric_lead_sec;
    if !target.is_finite() { return None; }
    if duration_sec.is_finite() && duration_sec > 0.0 && target >= duration_sec { return None; }
    Some(target.max(0.0))
}
