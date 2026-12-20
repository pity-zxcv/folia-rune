use crate::source_capabilities::{folium_custom_capability_matches, folium_source_required_members, is_folium_standard_capability, parse_folium_capability_key, supports_folium_capability};
use serde_json::{Map, Value, json};

#[derive(Clone, Debug)]
pub struct FoliumSourceParts {
    pub parts: Map<String, Value>,
    pub custom: Vec<(String, Value)>,
    pub routes: Vec<String>,
}

impl FoliumSourceParts {
    pub fn get(&self, part: &str) -> Option<&Value> { self.parts.get(part) }
}

fn part_of(id: &str) -> Option<&'static str> {
    Some(match id {
        "search" => "search", "songs" => "songs", "playback.audio" => "audio", "playback.external" => "external",
        "playback.surface" => "surface", "reports" => "reports", "lyrics" => "lyrics", "auth" => "auth",
        "library" => "library", "catalog" => "catalog", "recommendations" => "recommendations", "explore" => "explore",
        "mutations" => "mutations", "covers" => "covers", "raw" => "raw", _ => return None,
    })
}

fn value_member(member: &str) -> bool { matches!(member, "backend" | "reservedParams" | "hosts") }

/// Reads capability keys in object order. JavaScript function detection is injected because functions cannot cross JSON.
pub fn read_folium_source_parts_with(
    mod_id: &str,
    capabilities: &Value,
    mut warn: impl FnMut(String),
    mut has_function: impl FnMut(&Value, &str) -> bool,
) -> FoliumSourceParts {
    let mut result = FoliumSourceParts { parts: Map::new(), custom: Vec::new(), routes: Vec::new() };
    let Some(object) = capabilities.as_object() else { return result };
    for (key, value) in object {
        if key.starts_with("x.") {
            if !folium_custom_capability_matches(key) || !key.starts_with(&format!("x.{mod_id}.")) {
                warn(format!("capability \"{key}\" is left out: a custom capability is named x.{mod_id}.<name>@<version>"));
            } else {
                result.custom.push((key.clone(), value.clone()));
            }
            continue;
        }
        let Some(parsed) = parse_folium_capability_key(key).filter(|parsed| is_folium_standard_capability(&parsed.id)) else {
            warn(format!("capability \"{key}\" is left out: this host knows no such capability"));
            continue;
        };
        let Some(part) = part_of(&parsed.id) else {
            warn(format!("capability \"{key}\" is left out: this host does not implement it"));
            continue;
        };
        if !supports_folium_capability(&parsed.id, parsed.version) {
            warn(format!("capability \"{key}\" is left out: this host does not implement it"));
            continue;
        }
        if !value.is_object() {
            warn(format!("capability \"{key}\" is left out: it must be an object"));
            continue;
        }
        let missing = folium_source_required_members()[&parsed.id].as_array().and_then(|members| {
            members.iter().filter_map(Value::as_str).find(|member| {
                if value_member(member) { value.get(*member).is_none() } else { !has_function(value, member) }
            }).map(str::to_owned)
        });
        if let Some(missing) = missing {
            warn(format!("capability \"{key}\" is left out: it has no {missing}"));
            continue;
        }
        result.parts.insert(part.to_owned(), value.clone());
        for route in ["audio", "external", "surface"] {
            if part == route { result.routes.push(route.to_owned()); }
        }
    }
    result
}

fn has(parts: Option<&Value>, member: &str, mut has_function: impl FnMut(&Value, &str) -> bool) -> bool {
    parts.is_some_and(|parts| has_function(parts, member))
}

/// The host capability matrix. Function-valued member detection is the same injected boundary as reading.
pub fn derive_folium_source_capabilities_with(parts: &FoliumSourceParts, mut has_function: impl FnMut(&Value, &str) -> bool) -> Value {
    json!({
        "search":parts.get("search").is_some(),
        "playback":parts.get("audio").is_some(),
        "lyrics":parts.get("lyrics").is_some(),
        "auth":parts.get("auth").is_some(),
        "userLibrary":parts.get("library").is_some(),
        "playlists":has(parts.get("catalog"),"getPlaylistTracks",&mut has_function),
        "albums":has(parts.get("catalog"),"getAlbumTracks",&mut has_function),
        "artists":has(parts.get("catalog"),"getArtistDetail",&mut has_function),
        "recommendations":parts.get("recommendations").is_some(),
        "mutations":parts.get("mutations").is_some(),
        "personalFmModes":parts.get("recommendations").and_then(|p|p.get("personalFmModes"))==Some(&Value::Bool(true)),
        "wordByWordLyrics":parts.get("lyrics").is_some(),
        "historyRecommendations":has(parts.get("recommendations"),"getHistoryDates",&mut has_function),
        "dailyStyleRecommendations":has(parts.get("recommendations"),"getDailyStyleGroups",&mut has_function),
        "recommendationPreferences":has(parts.get("recommendations"),"getRecommendationPreferences",&mut has_function)&&has(parts.get("recommendations"),"saveRecommendationPreferences",&mut has_function),
        "playlistSubscription":has(parts.get("mutations"),"subscribePlaylist",&mut has_function),
        "playlistTrackMutations":has(parts.get("mutations"),"updatePlaylistTracks",&mut has_function),
        "likes":has(parts.get("mutations"),"likeSong",&mut has_function),
        "userAlbums":has(parts.get("library"),"getUserAlbums",&mut has_function),
        "playbackReports":parts.get("reports").is_some(),
        "explore":parts.get("explore").is_some(),
        "externalPlayback":parts.get("external").is_some()||parts.get("surface").is_some(),
        "songDetail":parts.get("songs").is_some(),
    })
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64() != Some(0.0),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

fn access_of(value: Option<&Value>) -> &'static str {
    if value.and_then(Value::as_str) == Some("account") { "account" } else { "anonymous" }
}

pub fn derive_folium_source_declaration(parts: &FoliumSourceParts, get_availability_is_function: bool) -> Value {
    let mut out = Map::new();
    if let Some(search) = parts.get("search") { out.insert("search".into(), json!({"access":access_of(search.get("access"))})); }
    if let Some(songs) = parts.get("songs") {
        out.insert("songs".into(), json!({"access":access_of(songs.get("access")),"metadataMatch":songs.get("metadataMatch")==Some(&Value::Bool(true))&&parts.get("search").is_some()}));
    }
    if let Some(lyrics) = parts.get("lyrics") {
        let cross = if truthy(lyrics.get("crossSource")) && parts.get("search").is_some() {
            json!({"linesOnly":lyrics.pointer("/crossSource/linesOnly")==Some(&Value::Bool(true))})
        } else { Value::Null };
        out.insert("lyrics".into(), json!({"access":access_of(lyrics.get("access")),"crossSource":cross}));
    }
    out.insert("checksAvailability".into(), json!(get_availability_is_function));
    Value::Object(out)
}
