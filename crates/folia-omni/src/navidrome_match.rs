use crate::{OnlineMusicProviderRegistry,get_provider_song_metadata};
use serde_json::{Value,json};

pub fn navidrome_search_inputs(registry:&OnlineMusicProviderRegistry,navidrome_song:&Value)->Value{
    let metadata=get_provider_song_metadata(registry,Some(navidrome_song),None);
    let artist=metadata.get("artists").and_then(Value::as_array).map(|artists|artists.iter().filter_map(|artist|artist.get("name").and_then(Value::as_str)).filter(|name|!name.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    json!({
        "title":navidrome_song.get("name").and_then(Value::as_str).unwrap_or(""),
        "artist":artist,
        "album":metadata.get("album").and_then(|album|album.get("name")).and_then(Value::as_str).unwrap_or(""),
        "durationMs":metadata.get("durationMs").cloned().unwrap_or(json!(0)),
    })
}
pub fn navidrome_lyric_match_key(navidrome_song:&Value)->String{format!("navidrome:{}",navidrome_song.pointer("/navidromeData/id").and_then(Value::as_str).unwrap_or(""))}

/// Upstream serializes inputs plus lyric settings plus ready cross-source lyric participants.
pub fn navidrome_lyric_match_fingerprint(registry:&OnlineMusicProviderRegistry,navidrome_song:&Value,auto_use_best_lyric:bool,preferred_alternative_lyric_source:&str,lyric_participants_ready:&[&str])->String{
    serde_json::to_string(&json!([navidrome_search_inputs(registry,navidrome_song),auto_use_best_lyric,preferred_alternative_lyric_source,lyric_participants_ready])).unwrap()
}
pub fn navidrome_song_may_auto_match(match_data:Option<&Value>)->bool{
    let no_auto=match_data.and_then(|data|data.get("noAutoMatch")).and_then(Value::as_bool).unwrap_or(false);
    let pure=match_data.and_then(|data|data.get("matchedIsPureMusic")).and_then(Value::as_bool).unwrap_or(false);
    !no_auto&&!pure
}
