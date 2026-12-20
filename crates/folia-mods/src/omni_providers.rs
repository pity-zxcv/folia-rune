use crate::source_adapter_kit::source_finite;
use serde_json::{Map, Value, json};

pub fn is_folium_legacy_provider_song(value:&Value)->bool {
    value.get("id").is_some_and(Value::is_string)&&value.get("title").is_some_and(Value::is_string)
}

pub fn folium_legacy_to_unified_song(provider_id:&str,song:&Value)->Value {
    let id=song.get("id").and_then(Value::as_str).unwrap_or_default();
    let artists=song.get("artists").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate().map(|(index,name)|json!({"id":format!("{id}#artist{index}"),"name":name.as_str().unwrap_or_default()})).collect::<Vec<_>>();
    let mut album=Map::new();
    album.insert("id".into(),json!(format!("{id}#album")));
    album.insert("name".into(),json!(song.get("album").and_then(Value::as_str).unwrap_or_default()));
    if let Some(cover)=song.get("coverUrl").and_then(Value::as_str) { album.insert("coverUrl".into(),json!(cover)); }
    json!({
        "id":id,
        "name":song.get("title").and_then(Value::as_str).unwrap_or_default(),
        "artists":artists,
        "album":album,
        "durationMs":source_finite(song.get("durationMs").unwrap_or(&Value::Null)).unwrap_or(0.0),
        "sourceRef":{"kind":"online","providerId":provider_id,"mediaId":id},
    })
}

pub fn folium_legacy_to_provider_song(song:&Value)->Value {
    let media = if song.pointer("/sourceRef/kind").and_then(Value::as_str)==Some("online") {
        song.pointer("/sourceRef/mediaId").and_then(Value::as_str).unwrap_or_default().to_owned()
    } else {
        match song.get("id") { Some(Value::String(id))=>id.clone(), Some(Value::Number(id))=>id.to_string(), Some(Value::Bool(id))=>id.to_string(), _=>String::new() }
    };
    let mut out=Map::new();
    out.insert("id".into(),json!(media));
    out.insert("title".into(),json!(song.get("name").and_then(Value::as_str).unwrap_or_default()));
    out.insert("artists".into(),json!(song.get("artists").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|artist|artist.get("name").and_then(Value::as_str).unwrap_or_default()).collect::<Vec<_>>()));
    if let Some(album)=song.get("album").and_then(Value::as_object) {
        if let Some(name)=album.get("name").and_then(Value::as_str).filter(|name|!name.is_empty()) { out.insert("album".into(),json!(name)); }
        if let Some(cover)=album.get("coverUrl").and_then(Value::as_str) { out.insert("coverUrl".into(),json!(cover)); }
    }
    if let Some(duration)=source_finite(song.get("durationMs").unwrap_or(&Value::Null)).filter(|duration|*duration!=0.0) { out.insert("durationMs".into(),json!(duration)); }
    Value::Object(out)
}

pub fn folium_legacy_provider_capabilities(has_search:bool,has_audio:bool,has_lyrics:bool,has_song:bool)->Value {
    json!({
        "search":has_search,"playback":has_audio,"lyrics":has_lyrics,"auth":false,"userLibrary":false,"playlists":false,"albums":false,"artists":false,
        "recommendations":false,"mutations":false,"wordByWordLyrics":has_lyrics,"songDetail":has_song,
    })
}

pub fn normalize_folium_legacy_provider_song(provider_id:&str,raw:&Value)->Result<Value,String> {
    if raw.pointer("/sourceRef/kind").and_then(Value::as_str)==Some("online")&&raw.pointer("/sourceRef/providerId").and_then(Value::as_str)==Some(provider_id) { return Ok(raw.clone()) }
    if is_folium_legacy_provider_song(raw) { return Ok(folium_legacy_to_unified_song(provider_id,raw)) }
    Err(format!("{provider_id}: cannot normalize song"))
}

pub fn project_folium_legacy_search_page(provider_id:&str,page:&Value,offset:f64)->Value {
    let items=page.get("items").and_then(Value::as_array).cloned().unwrap_or_default().iter()
        .filter(|song|is_folium_legacy_provider_song(song))
        .map(|song|folium_legacy_to_unified_song(provider_id,song)).collect::<Vec<_>>();
    let mut out=Map::new();
    out.insert("nextOffset".into(),json!(offset+items.len() as f64));
    out.insert("items".into(),json!(items));
    out.insert("hasMore".into(),json!(page.get("hasMore")==Some(&Value::Bool(true))));
    if let Some(total)=source_finite(page.get("total").unwrap_or(&Value::Null)) { out.insert("total".into(),json!(total)); }
    // Match upstream insertion order for snapshot readability; JSON equality is semantic.
    Value::Object(out)
}

pub fn project_folium_legacy_audio_source(answer:&Value,quality:&str,fetched_at:f64)->Option<Value> {
    let url=answer.get("url").and_then(Value::as_str)?;
    let mut out=Map::new();
    out.insert("url".into(),json!(url));
    out.insert("fetchedAt".into(),json!(fetched_at));
    if let Some(expires)=source_finite(answer.get("expiresAt").unwrap_or(&Value::Null)) { out.insert("expiresAt".into(),json!(expires)); }
    out.insert("quality".into(),json!(quality));
    Some(Value::Object(out))
}

pub fn resolve_folium_legacy_lyrics_answer(answer:&Value)->Value {
    if !answer.is_object() { return json!({"lyrics":null,"isPureMusic":false}) }
    // Parsed lyric tracks are host async/parser integration; non-object fallback is exact here.
    json!({"lyrics":null,"isPureMusic":false})
}

pub fn validate_folium_omni_provider_definition(def:&Value)->Result<(),String> {
    // Function detection is a host boundary; callers pass JSON method presence as boolean truthy placeholders.
    let has=|name:&str|def.get(name).is_some_and(|value|value==&Value::Bool(true)||value.is_object());
    if !has("search")&&!has("getAudioUrl")&&!has("getLyrics") {
        return Err("omni.providers.register: implement at least one of search / getAudioUrl / getLyrics".into())
    }
    Ok(())
}
