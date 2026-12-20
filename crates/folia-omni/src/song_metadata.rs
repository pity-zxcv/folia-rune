use crate::OnlineMusicProviderRegistry;
use folia_core::get_playback_source_ref;
use serde_json::{Map, Value, json};

fn array_or_empty(value: Option<&Value>) -> Value {
    value.filter(|value| value.is_array()).cloned().unwrap_or_else(|| json!([]))
}

pub fn create_provider_song_metadata(song: &Value) -> Value {
    let cover_url = song
        .get("album")
        .and_then(|album| album.get("coverUrl"))
        .and_then(Value::as_str)
        .filter(|cover| !cover.is_empty())
        .map(str::to_owned);
    let album = if let Some(source_album) = song.get("album").filter(|album| album.is_object()) {
        let mut album = Map::new();
        if let Some(id) = source_album.get("id").filter(|value| !value.is_null()) {
            album.insert("id".to_owned(), id.clone());
        }
        if let Some(name) = source_album.get("name").filter(|value| !value.is_null()) {
            album.insert("name".to_owned(), name.clone());
        }
        if let Some(cover) = &cover_url {
            album.insert("coverUrl".to_owned(), json!(cover));
        }
        if let Some(entity_id) = source_album.get("entityId").filter(|value| !value.is_null()) {
            album.insert("entityId".to_owned(), entity_id.clone());
        }
        if let Some(catalog_ref) = source_album.get("catalogRef").filter(|value| !value.is_null()) {
            album.insert("catalogRef".to_owned(), catalog_ref.clone());
        }
        Value::Object(album)
    } else {
        json!({"id":0,"name":""})
    };
    let mut result = Map::new();
    result.insert("artists".to_owned(), array_or_empty(song.get("artists")));
    result.insert("album".to_owned(), album);
    result.insert(
        "durationMs".to_owned(),
        song.get("durationMs")
            .filter(|duration| duration.as_f64().is_some_and(|number| number.is_finite()))
            .cloned()
            .unwrap_or(json!(0)),
    );
    if let Some(cover) = cover_url {
        result.insert("coverUrl".to_owned(), json!(cover));
    }
    result.insert("aliases".to_owned(), array_or_empty(song.get("aliases")));
    result.insert("translatedNames".to_owned(), array_or_empty(song.get("translatedNames")));
    Value::Object(result)
}

fn provider_for<'a>(
    registry: &'a OnlineMusicProviderRegistry,
    song: &Value,
    provider_id: Option<&str>,
) -> Option<&'a crate::ProviderRegistration> {
    let source = get_playback_source_ref(song);
    let id = provider_id.unwrap_or_else(|| {
        if source.get("kind").and_then(Value::as_str) == Some("online") {
            source.get("providerId").and_then(Value::as_str).unwrap_or("")
        } else {
            ""
        }
    });
    registry.get(id)
}

pub fn get_provider_song_metadata(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> Value {
    let Some(song) = song else {
        return json!({"artists":[],"album":{"id":0,"name":""},"durationMs":0,"aliases":[],"translatedNames":[]});
    };
    provider_for(registry, song, provider_id)
        .and_then(|provider| provider.get_song_metadata.as_ref())
        .map(|get| get(song))
        .filter(|metadata| !metadata.is_null())
        .unwrap_or_else(|| create_provider_song_metadata(song))
}

pub fn get_song_artist_label(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> String {
    let Some(song) = song else { return String::new() };
    get_provider_song_metadata(registry, Some(song), provider_id)
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

pub fn get_song_album_label(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> String {
    song.map(|song| {
        get_provider_song_metadata(registry, Some(song), provider_id)
            .get("album")
            .and_then(|album| album.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    })
    .unwrap_or_default()
}

pub fn get_song_duration_ms(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> f64 {
    song.map(|song| {
        get_provider_song_metadata(registry, Some(song), provider_id)
            .get("durationMs")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    })
    .unwrap_or(0.0)
}

pub fn get_song_cover_url(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> Option<String> {
    song.and_then(|song| {
        get_provider_song_metadata(registry, Some(song), provider_id)
            .get("coverUrl")
            .and_then(Value::as_str)
            .map(str::to_owned)
    })
}

pub fn get_provider_song_page_url(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    provider_id: Option<&str>,
) -> Value {
    let Some(song) = song else { return Value::Null };
    provider_for(registry, song, provider_id)
        .and_then(|provider| provider.get_song_page_url.as_ref())
        .map(|get| get(song))
        .filter(|value| {
            !matches!(value, Value::Null | Value::Bool(false))
                && value.as_str() != Some("")
                && value.as_f64() != Some(0.0)
        })
        .unwrap_or(Value::Null)
}
