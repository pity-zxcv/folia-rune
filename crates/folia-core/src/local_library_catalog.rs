// Local-library name normalization, identity resolution, and catalog assignment construction.

use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lowercase(value: &str) -> String {
    value.chars().flat_map(char::to_lowercase).collect()
}

fn nfkc(value: &str) -> String {
    value.nfkc().collect()
}

pub fn normalize_local_library_name(value: &str) -> String {
    lowercase(&collapse_whitespace(nfkc(value).trim()))
}

pub fn clean_local_library_name(value: Option<&str>) -> Option<String> {
    let cleaned = collapse_whitespace(nfkc(value?).trim());
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

pub fn split_local_library_artist_names(value: Option<&str>) -> Vec<String> {
    let Some(cleaned) = clean_local_library_name(value) else { return Vec::new() };
    let mut seen = HashSet::new();
    cleaned
        .split([';', '；', '/', '／'])
        .filter_map(|part| clean_local_library_name(Some(part)))
        .filter(|part| seen.insert(normalize_local_library_name(part)))
        .collect()
}

fn utf16_to_byte_index(value: &str, utf16_index: usize) -> usize {
    if utf16_index == 0 {
        return 0;
    }
    let mut units = 0;
    for (byte_index, character) in value.char_indices() {
        if units >= utf16_index {
            return byte_index;
        }
        units += character.len_utf16();
    }
    value.len()
}

fn slice_utf16(value: &str, start: usize, end: Option<usize>) -> String {
    let byte_start = utf16_to_byte_index(value, start);
    let byte_end = end.map(|end| utf16_to_byte_index(value, end)).unwrap_or(value.len());
    value.get(byte_start..byte_end).unwrap_or("").to_owned()
}

fn index_of_utf16(haystack: &str, needle: &str) -> isize {
    haystack.find(needle).map(|byte| haystack[..byte].encode_utf16().count() as isize).unwrap_or(-1)
}

pub fn get_relative_parent_folder(song: &Value) -> String {
    let normalized_path = song.get("filePath").and_then(Value::as_str).unwrap_or("").replace('\\', "/");
    let last_slash = normalized_path.rfind('/').map(|index| index as isize).unwrap_or(-1);
    let parent =
        if last_slash > 0 { slice_utf16(&normalized_path, 0, Some(last_slash as usize)) } else { String::new() };
    let root = clean_local_library_name(song.get("folderName").and_then(Value::as_str)).unwrap_or_default();
    if root.is_empty() {
        return parent;
    }
    let root_index = index_of_utf16(&parent, &root);
    if root_index >= 0 {
        let start = root_index as usize + root.encode_utf16().count();
        slice_utf16(&parent, start, None).trim_matches('/').to_owned()
    } else {
        parent
    }
}

pub fn get_album_import_context_key(song: &Value, album_name: &str) -> String {
    [
        normalize_local_library_name(song.get("folderName").and_then(Value::as_str).unwrap_or("")),
        normalize_local_library_name(&get_relative_parent_folder(song)),
        normalize_local_library_name(album_name),
    ]
    .join("\0")
}

pub fn get_imported_album_name(song: &Value) -> Option<String> {
    clean_local_library_name(song.get("importedMetadata").and_then(|m| m.get("albumName")).and_then(Value::as_str))
}

pub fn get_imported_artist_names(song: &Value) -> Vec<String> {
    song.get("importedMetadata")
        .and_then(|metadata| metadata.get("artistNames"))
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).flat_map(|name| split_local_library_artist_names(Some(name))).collect())
        .unwrap_or_default()
}

pub fn get_matched_artist_names(song: &Value) -> Vec<String> {
    song.get("onlineMetadata")
        .and_then(|metadata| metadata.get("artists"))
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .flat_map(|name| split_local_library_artist_names(Some(name)))
                .collect()
        })
        .unwrap_or_default()
}

pub fn get_local_song_album_context_key(song: &Value) -> Option<String> {
    get_imported_album_name(song).map(|album| get_album_import_context_key(song, &album))
}

#[derive(Clone, Debug, Default)]
pub struct LocalLibraryIndex {
    pub entities_by_id: HashMap<String, Value>,
    pub entity_ids_by_alias: HashMap<String, Vec<String>>,
    pub assignments_by_song_id: HashMap<String, Value>,
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

pub fn build_local_library_index(entities: &[Value], assignments: &[Value]) -> LocalLibraryIndex {
    let mut entity_ids_by_alias: HashMap<String, Vec<String>> = HashMap::new();
    for entity in entities {
        let Some(kind) = entity.get("kind").and_then(Value::as_str) else { continue };
        let Some(id) = entity.get("id").and_then(Value::as_str) else { continue };
        for alias in strings(entity.get("normalizedAliases").or_else(|| entity.get("normalized_aliases"))) {
            entity_ids_by_alias.entry(format!("{kind}:{alias}")).or_default().push(id.to_owned());
        }
    }
    LocalLibraryIndex {
        entities_by_id: entities
            .iter()
            .filter_map(|entity| entity.get("id").and_then(Value::as_str).map(|id| (id.to_owned(), entity.clone())))
            .collect(),
        entity_ids_by_alias,
        assignments_by_song_id: assignments
            .iter()
            .filter_map(|assignment| {
                assignment.get("songId").and_then(Value::as_str).map(|id| (id.to_owned(), assignment.clone()))
            })
            .collect(),
    }
}

pub fn follow_entity_redirect(entity_id: &str, entities_by_id: &HashMap<String, Value>) -> Option<String> {
    let mut current = entities_by_id.get(entity_id);
    let mut visited = HashSet::new();
    while let Some(entity) = current {
        let Some(merged_into) = entity.get("mergedInto").and_then(Value::as_str) else { break };
        let id = entity.get("id").and_then(Value::as_str)?;
        if !visited.insert(id.to_owned()) {
            break;
        }
        current = entities_by_id.get(merged_into);
    }
    current.and_then(|entity| entity.get("id")).and_then(Value::as_str).map(str::to_owned)
}

pub fn get_active_entities(entities: &[Value], kind: Option<&str>) -> Vec<Value> {
    entities
        .iter()
        .filter(|entity| {
            entity.get("mergedInto").is_none_or(Value::is_null)
                && kind.is_none_or(|kind| entity.get("kind").and_then(Value::as_str) == Some(kind))
        })
        .cloned()
        .collect()
}

fn dedupe_preserving_order(values: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    values.into_iter().filter(|value| seen.insert(value.clone())).collect()
}

pub struct ResolvedLocalLibraryEntity {
    pub entity: Value,
    pub created: bool,
}

pub fn resolve_local_library_entity(
    entities: &[Value],
    index: Option<&LocalLibraryIndex>,
    kind: &str,
    name: &str,
    current_entity_id: Option<&str>,
    preferred_entity_ids: &[String],
    now: f64,
    create_id: impl FnOnce() -> String,
) -> Option<ResolvedLocalLibraryEntity> {
    let display_name = clean_local_library_name(Some(name))?;
    let normalized_name = normalize_local_library_name(&display_name);
    let built;
    let index = if let Some(index) = index {
        index
    } else {
        built = build_local_library_index(entities, &[]);
        &built
    };
    let candidate_ids = index
        .entity_ids_by_alias
        .get(&format!("{kind}:{normalized_name}"))
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| follow_entity_redirect(&id, &index.entities_by_id))
        .collect::<Vec<_>>();
    let unique_candidate_ids = dedupe_preserving_order(candidate_ids);
    let mut contextual_ids = Vec::new();
    if let Some(current) = current_entity_id {
        contextual_ids.push(current.to_owned());
    }
    contextual_ids.extend(preferred_entity_ids.iter().cloned());
    let contextual_match = contextual_ids
        .into_iter()
        .filter_map(|id| follow_entity_redirect(&id, &index.entities_by_id))
        .find(|id| unique_candidate_ids.contains(id));
    let resolved_id =
        if unique_candidate_ids.len() == 1 { unique_candidate_ids.first().cloned() } else { contextual_match };
    if let Some(resolved) = resolved_id.and_then(|id| index.entities_by_id.get(&id)) {
        return Some(ResolvedLocalLibraryEntity { entity: resolved.clone(), created: false });
    }
    let mut entity = Map::new();
    entity.insert("id".to_owned(), json!(create_id()));
    entity.insert("kind".to_owned(), json!(kind));
    entity.insert("displayName".to_owned(), json!(display_name.clone()));
    entity.insert("aliases".to_owned(), json!([display_name]));
    entity.insert("normalizedAliases".to_owned(), json!([normalized_name]));
    if unique_candidate_ids.len() > 1 {
        entity.insert("needsReview".to_owned(), json!(true));
    }
    entity.insert("createdAt".to_owned(), json!(now));
    entity.insert("updatedAt".to_owned(), json!(now));
    Some(ResolvedLocalLibraryEntity { entity: Value::Object(entity), created: true })
}

pub fn append_unique_strings(values: &[String]) -> Vec<String> {
    dedupe_preserving_order(values.to_vec())
}

pub fn create_local_library_entity_id(uuid: Option<String>, now: f64, random: f64) -> String {
    uuid.unwrap_or_else(|| {
        let mut fraction = random.fract();
        let mut random_text = String::new();
        for _ in 0..11 {
            if fraction == 0.0 {
                break;
            }
            fraction *= 36.0;
            let digit = fraction.floor() as u32;
            random_text.push(char::from_digit(digit.min(35), 36).unwrap_or('0'));
            fraction = fraction.fract();
        }
        format!("local-entity-{}-{}", now as u64, random_text)
    })
}

pub fn resolve_entity_names(
    entities: &mut Vec<Value>,
    kind: &str,
    names: &[String],
    preferred_entity_ids: &[String],
    now: f64,
    mut create_id: impl FnMut() -> String,
) -> Vec<String> {
    let mut ids = Vec::new();
    for name in names {
        let Some(resolved) =
            resolve_local_library_entity(entities, None, kind, name, None, preferred_entity_ids, now, &mut create_id)
        else {
            continue;
        };
        if resolved.created {
            entities.push(resolved.entity.clone());
        }
        if let Some(id) = resolved.entity.get("id").and_then(Value::as_str) {
            ids.push(id.to_owned());
        }
    }
    append_unique_strings(&ids)
}

pub fn create_local_library_assignment(
    song_id: &str,
    artist_entity_ids: &[String],
    album_entity_id: Option<&str>,
    origin: &str,
    now: f64,
) -> Value {
    json!({
        "songId": song_id,
        "artistEntityIds": artist_entity_ids,
        "artistOrigin": origin,
        "albumEntityId": album_entity_id,
        "albumOrigin": origin,
        "updatedAt": now,
    })
}
