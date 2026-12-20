//! Read-only readers for the Chromium stores in an Electron profile:
//! `Local Storage/leveldb` (Chrome local storage) and `IndexedDB/*.indexeddb.leveldb`
//! (KineticPlayerDB and FoliaPlaylistsDB). Nothing in this module writes to the profile.

use std::collections::BTreeMap;
use std::path::Path;

use chromium_storage_indexeddb::{IdbKey, IndexedDbRecord, RecordValue, V8Value};
use serde_json::{Map, Value};

use crate::report::ImportReport;

#[derive(Debug, Clone)]
pub(crate) struct LocalStorageSnapshot {
    pub origin: String,
    pub values: BTreeMap<String, String>,
}

/// Keep the newest record for each LevelDB user key and drop tombstones. `leveldb_core` returns
/// every raw record (SSTables and WALs) including superseded versions, so a reader that wants the
/// current state has to merge by sequence number first.
fn merge_latest(mut records: Vec<leveldb_core::Record>) -> Vec<leveldb_core::Record> {
    let mut latest: BTreeMap<Vec<u8>, leveldb_core::Record> = BTreeMap::new();
    records.sort_by_key(|record| record.seq);
    for record in records {
        match latest.get(&record.key) {
            Some(existing) if existing.seq > record.seq => {}
            Some(existing) if existing.seq == record.seq && !existing.deleted && record.deleted => {}
            _ => {
                latest.insert(record.key.clone(), record);
            }
        }
    }
    let mut current: Vec<leveldb_core::Record> = latest.into_values().filter(|record| !record.deleted).collect();
    current.sort_by(|a, b| a.key.cmp(&b.key));
    current
}

fn is_devtools_origin(origin: &str) -> bool {
    origin.starts_with("devtools://") || origin.starts_with("chrome-devtools://")
}

pub(crate) fn read_local_storage(profile_dir: &Path, report: &mut ImportReport) -> Option<LocalStorageSnapshot> {
    let dir = profile_dir.join("Local Storage").join("leveldb");
    if !dir.is_dir() {
        return None;
    }
    let records = match leveldb_core::read_dir(&dir) {
        Ok(records) => records,
        Err(error) => {
            report.skipped("localStorage", "Local Storage/leveldb", format!("cannot read LevelDB directory: {error}"));
            return None;
        }
    };
    let current = merge_latest(records);
    let decoded = leveldb_forensic::decode_local_storage_records(&current);
    let mut origins: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut lossy_skipped = 0usize;
    for record in decoded {
        if let leveldb_forensic::LocalStorageRecord::Data { origin, script_key, value, deleted, .. } = record {
            if deleted {
                continue;
            }
            if script_key.lossy || value.lossy || script_key.text.is_empty() {
                lossy_skipped += 1;
                continue;
            }
            origins.entry(origin).or_default().insert(script_key.text, value.text);
        }
    }
    if lossy_skipped > 0 {
        report.skipped(
            "localStorage",
            "Local Storage/leveldb",
            format!("{lossy_skipped} record(s) had a lossy or empty key/value encoding and were ignored"),
        );
    }
    if origins.is_empty() {
        report.skipped("localStorage", "Local Storage/leveldb", "no readable localStorage records");
        return None;
    }

    let origin_list: Vec<(String, BTreeMap<String, String>)> = origins.into_iter().collect();
    let score = |values: &BTreeMap<String, String>| -> (usize, usize) {
        let known = values.keys().filter(|key| crate::mapping::is_folia_renderer_key(key)).count();
        (known, values.len())
    };
    let mut selected_index = 0usize;
    let mut selected_score = score(&origin_list[0].1);
    for (index, (origin, values)) in origin_list.iter().enumerate().skip(1) {
        let (known, total) = score(values);
        let better = known > selected_score.0
            || (known == selected_score.0
                && ((is_devtools_origin(&origin_list[selected_index].0) && !is_devtools_origin(origin))
                    || total > selected_score.1));
        if better {
            selected_index = index;
            selected_score = (known, total);
        }
    }
    for (index, (origin, values)) in origin_list.iter().enumerate() {
        if index != selected_index {
            report.skipped(
                "localStorage",
                format!("origin:{origin}"),
                format!("other localStorage origin ignored ({} key(s))", values.len()),
            );
        }
    }
    let (origin, values) = origin_list.into_iter().nth(selected_index)?;
    Some(LocalStorageSnapshot { origin, values })
}

#[derive(Debug, Clone)]
pub(crate) struct IdbRow {
    pub database: String,
    pub store: String,
    pub key: IdbKey,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub(crate) struct IdbUndecoded {
    pub database: String,
    pub store: String,
    pub key: String,
}

#[derive(Debug, Clone)]
pub(crate) struct IdbStoreSummary {
    pub database: String,
    pub store: String,
    pub total: usize,
    pub decoded: usize,
    pub undecoded: usize,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct IndexedDbSnapshot {
    pub dirs: Vec<String>,
    pub rows: Vec<IdbRow>,
    pub undecoded: Vec<IdbUndecoded>,
    pub stores: Vec<IdbStoreSummary>,
}

fn idb_key_label(key: &IdbKey) -> String {
    match key {
        IdbKey::String(value) => value.clone(),
        IdbKey::Number(value) => format!("number:{value}"),
        IdbKey::Date(value) => format!("date:{value}"),
        IdbKey::Binary(bytes) => format!("binary:{} bytes", bytes.len()),
        IdbKey::Array(parts) => format!("[{}]", parts.iter().map(idb_key_label).collect::<Vec<_>>().join(", ")),
        IdbKey::Null => "null".to_owned(),
        IdbKey::Min => "<min>".to_owned(),
        IdbKey::Invalid(_) => "<invalid>".to_owned(),
    }
}

pub(crate) fn idb_key_string(key: &IdbKey) -> Option<String> {
    match key {
        IdbKey::String(value) => Some(value.clone()),
        _ => None,
    }
}

pub(crate) fn idb_key_array(key: &IdbKey) -> Option<&[IdbKey]> {
    match key {
        IdbKey::Array(parts) => Some(parts),
        _ => None,
    }
}

fn v8_to_json(value: &V8Value) -> Value {
    match value {
        V8Value::Undefined | V8Value::Null | V8Value::Hole => Value::Null,
        V8Value::Bool(flag) => Value::Bool(*flag),
        V8Value::Int(number) => Value::Number((*number).into()),
        V8Value::Double(number) => {
            serde_json::Number::from_f64(*number).map_or(Value::Null, Value::Number)
        }
        V8Value::BigInt(text) => Value::String(text.clone()),
        V8Value::String(text) => Value::String(text.clone()),
        V8Value::Date(ms) => serde_json::Number::from_f64(*ms).map_or(Value::Null, Value::Number),
        V8Value::RegExp { source, .. } => Value::String(format!("regexp:{source}")),
        V8Value::Array(items) => Value::Array(items.iter().map(v8_to_json).collect()),
        V8Value::Object(pairs) => {
            let mut map = Map::new();
            for (key, value) in pairs {
                map.insert(key.clone(), v8_to_json(value));
            }
            Value::Object(map)
        }
        V8Value::Map(pairs) => {
            let mut map = Map::new();
            let mut all_string = true;
            for (key, value) in pairs {
                if let V8Value::String(name) = key {
                    map.insert(name.clone(), v8_to_json(value));
                } else {
                    all_string = false;
                    break;
                }
            }
            if all_string {
                Value::Object(map)
            } else {
                Value::Array(
                    pairs
                        .iter()
                        .map(|(key, value)| Value::Array(vec![v8_to_json(key), v8_to_json(value)]))
                        .collect(),
                )
            }
        }
        V8Value::Set(items) => Value::Array(items.iter().map(v8_to_json).collect()),
        V8Value::ArrayBuffer(bytes) => Value::String(format!("<arraybuffer:{} bytes>", bytes.len())),
        V8Value::NumberObject(number) => {
            serde_json::Number::from_f64(*number).map_or(Value::Null, Value::Number)
        }
        V8Value::StringObject(text) => Value::String(text.clone()),
        V8Value::BooleanObject(flag) => Value::Bool(*flag),
        V8Value::BigIntObject(text) => Value::String(text.clone()),
    }
}

fn interesting_store(database: &str, store: &str, key: &IdbKey) -> bool {
    match (database, store) {
        ("FoliaPlaylistsDB", "playlists" | "entries" | "meta") => true,
        ("KineticPlayerDB", "local_music") => true,
        ("KineticPlayerDB", "api_cache" | "user_cache") => {
            let name = idb_key_string(key).unwrap_or_default();
            name == "local_playlists"
                || name == "local_dir_handles"
                || name.starts_with("local_snapshot_")
                || name.starts_with("folia_playlist")
        }
        _ => false,
    }
}

pub(crate) fn read_indexeddb(profile_dir: &Path, report: &mut ImportReport) -> IndexedDbSnapshot {
    let mut snapshot = IndexedDbSnapshot::default();
    let root = profile_dir.join("IndexedDB");
    if !root.is_dir() {
        return snapshot;
    }
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) => {
            report.skipped("IndexedDB", "IndexedDB", format!("cannot list IndexedDB directory: {error}"));
            return snapshot;
        }
    };
    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    paths.sort();
    for path in paths {
        let dir_name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if !dir_name.contains("indexeddb") {
            continue;
        }
        snapshot.dirs.push(dir_name.clone());
        let raw = match leveldb_core::read_dir(&path) {
            Ok(records) => records,
            Err(error) => {
                report.skipped(
                    "IndexedDB",
                    dir_name.clone(),
                    format!("cannot read IndexedDB LevelDB directory: {error}"),
                );
                continue;
            }
        };
        let current = merge_latest(raw);
        let decoded: Vec<IndexedDbRecord> = chromium_storage_indexeddb::decode_records(&current);
        let mut counts: BTreeMap<(String, String), (usize, usize, usize)> = BTreeMap::new();
        for record in decoded {
            if record.deleted {
                continue;
            }
            let database = record.database.clone().unwrap_or_else(|| format!("#{}", record.database_id));
            let store = record.object_store.clone().unwrap_or_else(|| format!("#{}", record.object_store_id));
            let interesting = interesting_store(&database, &store, &record.key);
            let count = counts.entry((database.clone(), store.clone())).or_insert((0, 0, 0));
            count.0 += 1;
            match &record.value {
                RecordValue::V8(value) => {
                    count.1 += 1;
                    if interesting {
                        snapshot.rows.push(IdbRow {
                            database,
                            store,
                            key: record.key.clone(),
                            value: v8_to_json(value),
                        });
                    }
                }
                RecordValue::Undecoded { .. } => {
                    count.2 += 1;
                    if interesting {
                        snapshot.undecoded.push(IdbUndecoded {
                            database,
                            store,
                            key: idb_key_label(&record.key),
                        });
                    }
                }
            }
        }
        for ((database, store), (total, decoded, undecoded)) in counts {
            snapshot.stores.push(IdbStoreSummary { database, store, total, decoded, undecoded });
        }
    }
    snapshot
}

/// Convert one JSON value to `toml::Value`. JSON nulls have no TOML counterpart and are omitted
/// by the caller; this returns `None` for them.
pub(crate) fn json_to_toml(value: &Value) -> Option<toml::Value> {
    match value {
        Value::Null => None,
        Value::Bool(flag) => Some(toml::Value::Boolean(*flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Some(toml::Value::Integer(integer))
            } else {
                number.as_f64().map(toml::Value::Float)
            }
        }
        Value::String(text) => Some(toml::Value::String(text.clone())),
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Some(converted) = json_to_toml(item) {
                    out.push(converted);
                }
            }
            Some(toml::Value::Array(out))
        }
        Value::Object(map) => {
            let mut table = toml::map::Map::new();
            for (key, item) in map {
                if let Some(converted) = json_to_toml(item) {
                    table.insert(key.clone(), converted);
                }
            }
            Some(toml::Value::Table(table))
        }
    }
}
