use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{SyncedThemeSource, create_song_sync_fingerprint, fingerprint::source_ref};

const DUAL_THEME_CACHE_PREFIX: &str = "dual_theme_";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSyncRegistryRecord {
    pub fingerprint: String,
    pub cache_key: String,
    pub updated_at: String,
    pub source: SyncedThemeSource,
}

/// `parseRegistryRecord`: shape failures reject; unknown sources normalize to `manual`.
pub fn parse_registry_record(value: &Value) -> Option<ThemeSyncRegistryRecord> {
    let object = value.as_object()?;
    let fingerprint = object.get("fingerprint")?.as_str()?.to_owned();
    let cache_key = object.get("cacheKey")?.as_str()?.to_owned();
    let updated_at = object.get("updatedAt")?.as_str()?.to_owned();
    let source = match object.get("source").and_then(Value::as_str) {
        Some("auto") => SyncedThemeSource::Auto,
        Some("fallback") => SyncedThemeSource::Fallback,
        Some("edited") => SyncedThemeSource::Edited,
        _ => SyncedThemeSource::Manual,
    };
    Some(ThemeSyncRegistryRecord { fingerprint, cache_key, updated_at, source })
}

fn js_encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `createLegacyNeteaseThemeSyncRecord`; invalid timestamps are rejected rather than throwing the
/// upstream `RangeError` across an async boundary.
pub fn create_legacy_netease_theme_sync_record(cache_key: &str, timestamp_ms: f64) -> Option<ThemeSyncRegistryRecord> {
    let digits = cache_key.strip_prefix(DUAL_THEME_CACHE_PREFIX)?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if !timestamp_ms.is_finite() {
        return None;
    }
    let milliseconds = timestamp_ms as i64;
    let seconds = milliseconds.div_euclid(1000);
    let nanos = milliseconds.rem_euclid(1000) as u32 * 1_000_000;
    let updated_at = Utc.timestamp_opt(seconds, nanos).single()?.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    Some(ThemeSyncRegistryRecord {
        fingerprint: format!("netease:id:{digits}"),
        cache_key: cache_key.to_owned(),
        updated_at,
        source: SyncedThemeSource::Manual,
    })
}

/// `getNeteaseThemeCacheKeyFromFingerprint`.
pub fn get_netease_theme_cache_key_from_fingerprint(fingerprint: &str) -> Option<String> {
    let digits = fingerprint.strip_prefix("netease:id:")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("{DUAL_THEME_CACHE_PREFIX}{digits}"))
}

/// `getThemeCacheKeyFromFingerprint`, including JavaScript `encodeURIComponent` byte escaping.
pub fn get_theme_cache_key_from_fingerprint(fingerprint: &str) -> String {
    get_netease_theme_cache_key_from_fingerprint(fingerprint)
        .unwrap_or_else(|| format!("{DUAL_THEME_CACHE_PREFIX}sync_{}", js_encode_uri_component(fingerprint)))
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Array(_) | Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|object| object.get(key))
}

/// `getPlaybackSongKey` for the song shapes this crate fingerprints.
pub fn playback_song_key(song: &Value) -> String {
    let source = source_ref(song);
    if get(&source, "kind").and_then(Value::as_str) == Some("online") {
        let provider = get(&source, "providerId").map(js_string).unwrap_or_else(|| "undefined".to_owned());
        let media_id = get(&source, "mediaId").map(js_string).unwrap_or_else(|| "undefined".to_owned());
        return format!("online:{provider}:{media_id}");
    }
    let kind = get(&source, "kind").map(js_string).unwrap_or_else(|| "undefined".to_owned());
    let media_id = get(&source, "mediaId").map(js_string).unwrap_or_else(|| "undefined".to_owned());
    format!("{kind}:{media_id}")
}

/// The record-construction half of `registerThemeSyncRecordForSong`; persistence is host storage.
pub fn build_theme_sync_record_for_song(
    song: Option<&Value>,
    source: SyncedThemeSource,
    updated_at: &str,
) -> Option<ThemeSyncRegistryRecord> {
    let song = song?;
    let fingerprint = create_song_sync_fingerprint(Some(song))?;
    if song.get("id").is_none_or(Value::is_null) {
        return None;
    }
    Some(ThemeSyncRegistryRecord {
        fingerprint,
        cache_key: format!("{DUAL_THEME_CACHE_PREFIX}{}", playback_song_key(song)),
        updated_at: updated_at.to_owned(),
        source,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeRegistryMigrationPlan {
    /// Rows passed to one `upsertThemeRegistryEntries` call. The call happens even when this is
    /// empty, as long as a legacy raw key existed upstream.
    pub records_to_migrate: Vec<ThemeSyncRegistryRecord>,
    pub remove_legacy_key: bool,
}

fn legacy_records(raw: &str) -> Vec<ThemeSyncRegistryRecord> {
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    object
        .into_iter()
        .filter_map(|(fingerprint, value)| {
            parse_registry_record(&value).filter(|record| record.fingerprint == fingerprint)
        })
        .collect()
}

fn js_date_newer(left: &str, right: &str) -> bool {
    match (crate::date::parse_js_date_ms(left), crate::date::parse_js_date_ms(right)) {
        (Some(left), Some(right)) => left > right,
        _ => false,
    }
}

/// `migrateLegacyThemeSyncRegistry`: newer legacy rows win; malformed rows are ignored; a present
/// malformed raw key still causes one empty upsert and is then removed when unchanged.
pub fn plan_legacy_theme_sync_registry_migration(
    legacy_raw: Option<&str>,
    stored_records: &[Value],
) -> Option<ThemeRegistryMigrationPlan> {
    let legacy_raw = legacy_raw?;
    let stored = stored_records
        .iter()
        .filter_map(parse_registry_record)
        .map(|record| (record.fingerprint.clone(), record))
        .collect::<std::collections::HashMap<_, _>>();
    let records_to_migrate = legacy_records(legacy_raw)
        .into_iter()
        .filter(|record| {
            stored.get(&record.fingerprint).is_none_or(|stored| js_date_newer(&record.updated_at, &stored.updated_at))
        })
        .collect();
    Some(ThemeRegistryMigrationPlan { records_to_migrate, remove_legacy_key: true })
}

/// Storage boundary replacing upstream IndexedDB/localStorage. Implementations may back it with the
/// native app's durable store; operation order and filtering stay in this crate.
pub trait ThemeRegistryStorage {
    fn registry_available(&mut self) -> bool;
    fn read_legacy_raw(&mut self) -> Option<String>;
    fn remove_legacy_raw_if_matches(&mut self, expected_raw: &str);
    fn stored_entries(&mut self) -> Vec<Value>;
    fn upsert_entries(&mut self, records: &[ThemeSyncRegistryRecord]);
}

fn migrate_legacy_registry<S: ThemeRegistryStorage + ?Sized>(storage: &mut S) {
    let raw = storage.read_legacy_raw();
    let stored = storage.stored_entries();
    if let Some(plan) = plan_legacy_theme_sync_registry_migration(raw.as_deref(), &stored) {
        storage.upsert_entries(&plan.records_to_migrate);
        if plan.remove_legacy_key {
            if let Some(raw) = raw {
                storage.remove_legacy_raw_if_matches(&raw);
            }
        }
    }
}

/// `readThemeSyncRegistry`: unavailable/corrupt storage yields an empty map; malformed rows are omitted.
pub fn read_theme_sync_registry<S: ThemeRegistryStorage + ?Sized>(
    storage: &mut S,
) -> std::collections::HashMap<String, ThemeSyncRegistryRecord> {
    if !storage.registry_available() {
        return std::collections::HashMap::new();
    }
    migrate_legacy_registry(storage);
    storage
        .stored_entries()
        .iter()
        .filter_map(parse_registry_record)
        .map(|record| (record.fingerprint.clone(), record))
        .collect()
}

/// Rows accepted by `upsertThemeSyncRecords`: empty fingerprint/cache-key strings are dropped.
pub fn valid_theme_sync_records(records: &[ThemeSyncRegistryRecord]) -> Vec<ThemeSyncRegistryRecord> {
    records.iter().filter(|record| !record.fingerprint.is_empty() && !record.cache_key.is_empty()).cloned().collect()
}

pub fn upsert_theme_sync_records<S: ThemeRegistryStorage + ?Sized>(
    storage: &mut S,
    records: &[ThemeSyncRegistryRecord],
) {
    let valid = valid_theme_sync_records(records);
    if valid.is_empty() {
        return;
    }
    migrate_legacy_registry(storage);
    storage.upsert_entries(&valid);
}

pub fn upsert_theme_sync_record<S: ThemeRegistryStorage + ?Sized>(storage: &mut S, record: &ThemeSyncRegistryRecord) {
    upsert_theme_sync_records(storage, std::slice::from_ref(record));
}

pub fn get_theme_sync_registry_records<S: ThemeRegistryStorage + ?Sized>(
    storage: &mut S,
) -> Vec<ThemeSyncRegistryRecord> {
    read_theme_sync_registry(storage).into_values().collect()
}

pub fn register_theme_sync_record_for_song<S: ThemeRegistryStorage + ?Sized>(
    storage: &mut S,
    song: Option<&Value>,
    source: SyncedThemeSource,
    updated_at: &str,
) -> Option<ThemeSyncRegistryRecord> {
    let record = build_theme_sync_record_for_song(song, source, updated_at)?;
    upsert_theme_sync_record(storage, &record);
    Some(record)
}

pub fn register_theme_sync_record_for_song_if_missing<S: ThemeRegistryStorage + ?Sized>(
    storage: &mut S,
    song: Option<&Value>,
    source: SyncedThemeSource,
    updated_at: &str,
) -> Option<ThemeSyncRegistryRecord> {
    let record = build_theme_sync_record_for_song(song, source, updated_at)?;
    if read_theme_sync_registry(storage).contains_key(&record.fingerprint) {
        return None;
    }
    upsert_theme_sync_record(storage, &record);
    Some(record)
}
