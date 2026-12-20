use crate::{resolve_folium_source_lyrics_result,to_host_song,to_source_song};
use serde_json::Value;

pub fn to_host_fallback_song(platform_id:&str,song:&Value)->Value{to_host_song(platform_id,song)}
pub fn to_fallback_song(song:&Value)->Value{to_source_song(song)}
/// The async upstream parser boundary is already resolved by `resolve_folium_source_lyrics_result`'s Rust model.
pub fn to_provider_result(lyrics:&Value)->Value{
    if !lyrics.is_object(){return serde_json::json!({"lyrics":null,"isPureMusic":false})}
    let mut out=resolve_folium_source_lyrics_result(lyrics);
    if out.get("chorusRanges").is_some_and(Value::is_null){out.as_object_mut().map(|object|object.remove("chorusRanges"));}
    out
}
