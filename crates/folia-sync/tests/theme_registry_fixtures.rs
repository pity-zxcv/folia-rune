use folia_sync::{ThemeRegistryStorage, ThemeSyncRegistryRecord, read_theme_sync_registry};
use serde_json::{Value, json};

struct Storage {
    available: bool,
    raw: Option<String>,
    stored: Vec<Value>,
    upserts: Vec<Vec<ThemeSyncRegistryRecord>>,
    removed: Vec<String>,
}

impl ThemeRegistryStorage for Storage {
    fn registry_available(&mut self) -> bool {
        self.available
    }
    fn read_legacy_raw(&mut self) -> Option<String> {
        self.raw.clone()
    }
    fn remove_legacy_raw_if_matches(&mut self, expected_raw: &str) {
        if self.raw.as_deref() == Some(expected_raw) {
            self.removed.push("folia_sync_theme_registry_v1".to_owned());
            self.raw = None;
        }
    }
    fn stored_entries(&mut self) -> Vec<Value> {
        self.stored.clone()
    }
    fn upsert_entries(&mut self, records: &[ThemeSyncRegistryRecord]) {
        self.upserts.push(records.to_vec());
        for record in records {
            let value = serde_json::to_value(record).unwrap_or(Value::Null);
            if let Some(existing) = self.stored.iter_mut().find(|existing| {
                existing.get("fingerprint").and_then(Value::as_str) == Some(record.fingerprint.as_str())
            }) {
                *existing = value;
            } else {
                self.stored.push(value);
            }
        }
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/theme-registry-fixtures.json")).unwrap_or(Value::Null)
}

fn scenario_output(storage: &mut Storage) -> Value {
    let read = read_theme_sync_registry(storage);
    json!({
        "read": serde_json::to_value(read).unwrap_or(Value::Null),
        "upserts": serde_json::to_value(&storage.upserts).unwrap_or(Value::Null),
        "removed": storage.removed,
        "rawAfter": storage.raw,
    })
}

#[test]
fn legacy_registry_migration_matches_upstream() {
    let fixture = fixture();
    let legacy_raw = json!({
        "fp-old": {"fingerprint":"fp-old","cacheKey":"cache-old","updatedAt":"2024-01-02T00:00:00.000Z","source":"auto"},
        "fp-new": {"fingerprint":"fp-new","cacheKey":"cache-new","updatedAt":"2024-01-04T00:00:00.000Z","source":"unknown-becomes-manual"},
        "fp-mismatch": {"fingerprint":"fp-other","cacheKey":"cache-other","updatedAt":"2024-01-05T00:00:00.000Z","source":"edited"},
        "fp-invalid": {"fingerprint":"fp-invalid"},
    })
    .to_string();
    let stored = vec![
        json!({"fingerprint":"fp-old","cacheKey":"cache-old-stored","updatedAt":"2024-01-03T00:00:00.000Z","source":"edited"}),
        json!({"fingerprint":"fp-new","cacheKey":"cache-new-stored","updatedAt":"2024-01-01T00:00:00.000Z","source":"manual"}),
        json!({"malformed":true}),
    ];
    let mut storage =
        Storage { available: true, raw: Some(legacy_raw), stored, upserts: Vec::new(), removed: Vec::new() };
    assert_eq!(scenario_output(&mut storage), *fixture.get("migrated").unwrap());

    let mut malformed = Storage {
        available: true,
        raw: Some("{bad json".to_owned()),
        stored: Vec::new(),
        upserts: Vec::new(),
        removed: Vec::new(),
    };
    assert_eq!(scenario_output(&mut malformed), *fixture.get("malformed").unwrap());

    let mut absent =
        Storage { available: true, raw: None, stored: Vec::new(), upserts: Vec::new(), removed: Vec::new() };
    assert_eq!(scenario_output(&mut absent), *fixture.get("absent").unwrap());

    let mut unavailable =
        Storage { available: false, raw: None, stored: Vec::new(), upserts: Vec::new(), removed: Vec::new() };
    assert!(read_theme_sync_registry(&mut unavailable).is_empty());
}

#[test]
fn register_song_record_upserts_only_when_missing() {
    let song = json!({
        "id": "song-1",
        "sourceRef": {"kind":"local","mediaId":"media-1"},
        "name": "title",
        "artists": [{"name":"artist"}],
        "durationMs": 60000,
    });
    let mut storage =
        Storage { available: true, raw: None, stored: Vec::new(), upserts: Vec::new(), removed: Vec::new() };
    let first = folia_sync::register_theme_sync_record_for_song_if_missing(
        &mut storage,
        Some(&song),
        folia_sync::SyncedThemeSource::Auto,
        "2024-01-02T00:00:00.000Z",
    )
    .expect("first registration");
    assert_eq!(first.cache_key, "dual_theme_local:media-1");
    assert!(
        folia_sync::register_theme_sync_record_for_song_if_missing(
            &mut storage,
            Some(&song),
            folia_sync::SyncedThemeSource::Auto,
            "2024-01-03T00:00:00.000Z",
        )
        .is_none()
    );
    assert_eq!(storage.upserts.len(), 1);
}
