//! `localSongMetadata`: canonical imported/online metadata snapshots for local songs.

use serde_json::{Map, Value, json};

pub const EMBEDDED_METADATA_VERSION: u32 = 8;
pub const OLDEST_TRUSTED_EMBEDDED_METADATA_VERSION: u32 = 7;

pub fn has_read_embedded_metadata(song: &Value) -> bool {
    song.get("embeddedMetadataVersion").and_then(Value::as_u64).is_some_and(|version| version >= OLDEST_TRUSTED_EMBEDDED_METADATA_VERSION as u64)
}

pub fn strip_local_audio_extension(file_name: &str) -> String {
    for extension in ["mp3", "flac", "m4a", "wav", "ogg", "opus", "aac"] {
        let suffix = format!(".{extension}");
        if file_name.to_ascii_lowercase().ends_with(&suffix) {
            return file_name[..file_name.len() - suffix.len()].trim().to_owned();
        }
    }
    file_name.trim().to_owned()
}

fn optional_string(input: &Value, key: &str) -> Option<String> {
    input.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn string_list(input: &Value, key: &str) -> Vec<String> {
    input.get(key).and_then(Value::as_array).map(|values| values.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

/// `buildImportedMetadataSnapshot`: embedded values win; filename-derived values are marked as such.
pub fn build_imported_metadata_snapshot(input: &Value) -> Value {
    let file_name = input.get("fileName").and_then(Value::as_str).unwrap_or_default();
    let normalized_embedded_title = crate::clean_local_library_name(optional_string(input, "embeddedTitle").as_deref());
    let title = normalized_embedded_title
        .clone()
        .or_else(|| crate::clean_local_library_name(optional_string(input, "fallbackTitle").as_deref()))
        .unwrap_or_else(|| {
            let stripped = strip_local_audio_extension(file_name);
            if stripped.is_empty() { file_name.to_owned() } else { stripped }
        });
    let embedded_artist_names = string_list(input, "embeddedArtists")
        .iter()
        .flat_map(|name| crate::split_local_library_artist_names(Some(name)))
        .collect::<Vec<_>>();
    let single_embedded_artist_names = crate::split_local_library_artist_names(optional_string(input, "embeddedArtist").as_deref());
    let artist_names = if !embedded_artist_names.is_empty() {
        embedded_artist_names.clone()
    } else if !single_embedded_artist_names.is_empty() {
        single_embedded_artist_names.clone()
    } else {
        crate::split_local_library_artist_names(optional_string(input, "fallbackArtist").as_deref())
    };
    let artist_source = if !embedded_artist_names.is_empty() || !single_embedded_artist_names.is_empty() {
        "embedded"
    } else if !artist_names.is_empty() {
        "filename"
    } else {
        "none"
    };
    let album_name = crate::clean_local_library_name(
        optional_string(input, "embeddedAlbum").or_else(|| optional_string(input, "fallbackAlbum")).as_deref(),
    );
    let mut out = Map::new();
    out.insert("title".into(), json!(title));
    out.insert("titleSource".into(), json!(if normalized_embedded_title.is_some() { "embedded" } else { "filename" }));
    out.insert("artistNames".into(), json!(artist_names));
    out.insert("artistSource".into(), json!(artist_source));
    if let Some(album_name) = album_name {
        out.insert("albumName".into(), json!(album_name));
    }
    Value::Object(out)
}

pub fn get_local_song_imported_artist_names(song: &Value) -> Vec<String> {
    song.pointer("/importedMetadata/artistNames").and_then(Value::as_array).map(|names| names.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

pub fn get_local_song_imported_album_name(song: &Value) -> Option<String> {
    song.pointer("/importedMetadata/albumName").and_then(Value::as_str).map(str::to_owned)
}

pub fn get_local_song_online_cover_url(song: &Value) -> Option<String> {
    song.pointer("/onlineMetadata/coverUrl").and_then(Value::as_str).map(str::to_owned)
}

pub fn get_local_song_online_artist_names(online: Option<&Value>) -> Vec<String> {
    online
        .and_then(|online| online.get("artists"))
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| crate::clean_local_library_name(artist.get("name").and_then(Value::as_str)))
                .collect()
        })
        .unwrap_or_default()
}
