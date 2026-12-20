use folia_sync::{
    ThemeSyncRegistryRecord, create_legacy_netease_theme_sync_record, get_netease_theme_cache_key_from_fingerprint,
    get_theme_cache_key_from_fingerprint,
};
use serde_json::Value;

#[test]
fn registry_key_helpers_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sync-registry-fixtures.json")).unwrap();
    for row in fixture.get("legacyRecords").and_then(Value::as_array).unwrap() {
        let actual = create_legacy_netease_theme_sync_record(
            row.get("cacheKey").and_then(Value::as_str).unwrap_or_default(),
            row.get("timestamp").and_then(Value::as_f64).unwrap_or_default(),
        );
        let expected: Option<ThemeSyncRegistryRecord> =
            serde_json::from_value(row.get("output").cloned().unwrap()).unwrap();
        assert_eq!(actual, expected, "{row}");
    }
    for row in fixture.get("neteaseKeys").and_then(Value::as_array).unwrap() {
        assert_eq!(
            get_netease_theme_cache_key_from_fingerprint(row.get("input").and_then(Value::as_str).unwrap_or_default()),
            row.get("output").and_then(Value::as_str).map(str::to_owned),
            "{row}"
        );
    }
    for row in fixture.get("cacheKeys").and_then(Value::as_array).unwrap() {
        assert_eq!(
            get_theme_cache_key_from_fingerprint(row.get("input").and_then(Value::as_str).unwrap_or_default()),
            row.get("output").and_then(Value::as_str).unwrap_or_default(),
            "{row}"
        );
    }
}
