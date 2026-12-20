use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::registry::{ThemeRegistryStorage, ThemeSyncRegistryRecord};
use crate::repository_io::{SyncCacheEntry, SyncRepositoryHost};
use crate::sync_config::{SYNC_CONFIG_STORAGE_KEY, SYNC_STATUS_STORAGE_KEY, SyncConfigStorage};
use crate::{SyncRuntimeStatus, SyncStatusState, ThemeSyncWatermark};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheRow {
    timestamp_ms: f64,
    value: Value,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    entries: BTreeMap<String, CacheRow>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    records: Vec<ThemeSyncRegistryRecord>,
}

/// Durable JSON-backed native storage for the sync host traits. This is the architectural replacement
/// for upstream IndexedDB/localStorage: operation semantics stay in `registry`/`repository_io`, while
/// this type only persists the same rows atomically.
#[derive(Debug, Clone)]
pub struct SyncFileStore {
    root: PathBuf,
    available: bool,
    cache: BTreeMap<String, CacheRow>,
    registry: Vec<ThemeSyncRegistryRecord>,
    watermark: Option<ThemeSyncWatermark>,
    status: SyncRuntimeStatus,
    legacy_registry_raw: Option<String>,
}

impl SyncFileStore {
    const CACHE_FILE: &'static str = "theme-cache.json";
    const REGISTRY_FILE: &'static str = "theme-registry.json";
    const WATERMARK_FILE: &'static str = "theme-watermark.json";
    const STATUS_FILE: &'static str = "sync-status.json";
    const LEGACY_REGISTRY_FILE: &'static str = "legacy-theme-registry.txt";

    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let available = fs::create_dir_all(&root).is_ok();
        let cache = read_json::<CacheFile>(&root.join(Self::CACHE_FILE)).map(|file| file.entries).unwrap_or_default();
        let registry =
            read_json::<RegistryFile>(&root.join(Self::REGISTRY_FILE)).map(|file| file.records).unwrap_or_default();
        let watermark = read_json::<ThemeSyncWatermark>(&root.join(Self::WATERMARK_FILE));
        let status = read_json::<SyncRuntimeStatus>(&root.join(Self::STATUS_FILE)).unwrap_or_default();
        let legacy_registry_raw = fs::read_to_string(root.join(Self::LEGACY_REGISTRY_FILE)).ok();
        Self { root, available, cache, registry, watermark, status, legacy_registry_raw }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn status(&self) -> &SyncRuntimeStatus {
        &self.status
    }

    /// Test/import hook for an upstream legacy localStorage payload. Normal runtime removal goes
    /// through the migration path exactly as upstream.
    pub fn set_legacy_registry_raw(&mut self, raw: Option<String>) {
        self.legacy_registry_raw = raw.clone();
        if let Some(raw) = raw {
            let _ = fs::write(self.root.join(Self::LEGACY_REGISTRY_FILE), raw);
        } else {
            let _ = fs::remove_file(self.root.join(Self::LEGACY_REGISTRY_FILE));
        }
    }

    fn write_text_atomic(&self, path: &Path, text: &str) {
        if !self.available {
            return;
        }
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }

    fn write_json<T: Serialize>(&self, file: &str, value: &T) {
        if let Ok(text) = serde_json::to_string(value) {
            self.write_text_atomic(&self.root.join(file), &text);
        }
    }

    fn persist_cache_file(&self) {
        self.write_json(Self::CACHE_FILE, &CacheFile { entries: self.cache.clone() });
    }

    fn save_registry(&self) {
        self.write_json(Self::REGISTRY_FILE, &RegistryFile { records: self.registry.clone() });
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn now_ms() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64
}

impl SyncConfigStorage for SyncFileStore {
    fn read_key(&mut self, key: &str) -> Option<String> {
        let file = match key {
            SYNC_CONFIG_STORAGE_KEY => "sync-config.json",
            SYNC_STATUS_STORAGE_KEY => Self::STATUS_FILE,
            _ => return None,
        };
        fs::read_to_string(self.root.join(file)).ok()
    }

    fn write_key(&mut self, key: &str, value: &str) {
        let file = match key {
            SYNC_CONFIG_STORAGE_KEY => "sync-config.json",
            SYNC_STATUS_STORAGE_KEY => Self::STATUS_FILE,
            _ => return,
        };
        self.write_text_atomic(&self.root.join(file), value);
        if key == SYNC_STATUS_STORAGE_KEY {
            if let Ok(status) = serde_json::from_str::<SyncRuntimeStatus>(value) {
                self.status = status;
            }
        }
    }
}

impl ThemeRegistryStorage for SyncFileStore {
    fn registry_available(&mut self) -> bool {
        self.available
    }

    fn read_legacy_raw(&mut self) -> Option<String> {
        self.legacy_registry_raw.clone()
    }

    fn remove_legacy_raw_if_matches(&mut self, expected_raw: &str) {
        if self.legacy_registry_raw.as_deref() == Some(expected_raw) {
            self.set_legacy_registry_raw(None);
        }
    }

    fn stored_entries(&mut self) -> Vec<Value> {
        self.registry.iter().map(|record| serde_json::to_value(record).unwrap_or(Value::Null)).collect()
    }

    fn upsert_entries(&mut self, records: &[ThemeSyncRegistryRecord]) {
        for record in records {
            if let Some(existing) = self.registry.iter_mut().find(|existing| existing.fingerprint == record.fingerprint)
            {
                *existing = record.clone();
            } else {
                self.registry.push(record.clone());
            }
        }
        self.save_registry();
    }
}

impl SyncRepositoryHost for SyncFileStore {
    fn read_watermark(&mut self) -> Option<ThemeSyncWatermark> {
        self.watermark.clone()
    }

    fn write_watermark(&mut self, watermark: &ThemeSyncWatermark) {
        self.watermark = Some(watermark.clone());
        self.write_json(Self::WATERMARK_FILE, watermark);
    }

    fn cache_entries_by_prefix(&mut self, prefix: &str) -> Vec<SyncCacheEntry> {
        self.cache
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .map(|(key, row)| SyncCacheEntry { key: key.clone(), timestamp_ms: row.timestamp_ms })
            .collect()
    }

    fn get_cache(&mut self, key: &str) -> Option<Value> {
        self.cache.get(key).map(|row| row.value.clone())
    }

    fn save_cache(&mut self, key: &str, value: Value) {
        self.cache.insert(key.to_owned(), CacheRow { timestamp_ms: now_ms(), value });
        self.persist_cache_file();
    }

    fn registry_records(&mut self) -> Vec<ThemeSyncRegistryRecord> {
        self.registry.clone()
    }

    fn upsert_registry_records(&mut self, records: &[ThemeSyncRegistryRecord]) {
        <Self as ThemeRegistryStorage>::upsert_entries(self, records);
    }

    fn set_sync_success(&mut self, updated_at: &str) {
        self.status = SyncRuntimeStatus {
            state: SyncStatusState::Success,
            last_sync_at: Some(updated_at.to_owned()),
            last_error: None,
        };
        self.write_json(Self::STATUS_FILE, &self.status);
    }
}
