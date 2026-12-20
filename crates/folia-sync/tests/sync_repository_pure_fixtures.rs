use folia_sync::{
    SyncThemeBucketSummary, ThemeSyncRegistryRecord, ThemeSyncWatermark, are_dual_themes_equal,
    are_theme_buckets_equal, get_local_theme_registry_signature, is_remote_newer, is_theme_watermark_fresh,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/sync-repository-pure-fixtures.json")).unwrap()
}

#[test]
fn remote_newer_matches_upstream() {
    for row in fixture().get("remoteNewer").and_then(Value::as_array).unwrap() {
        assert_eq!(
            is_remote_newer(row.get("remote").and_then(Value::as_str), row.get("local").and_then(Value::as_str)),
            row.get("output").and_then(Value::as_bool).unwrap(),
            "{row}"
        );
    }
}

#[test]
fn registry_signature_matches_upstream_utf16_hash() {
    let records = vec![
        ThemeSyncRegistryRecord {
            fingerprint: "b".to_owned(),
            cache_key: "kb".to_owned(),
            updated_at: "2024-01-02T00:00:00.000Z".to_owned(),
            source: folia_sync::SyncedThemeSource::Auto,
        },
        ThemeSyncRegistryRecord {
            fingerprint: "emoji-🚀".to_owned(),
            cache_key: "ke".to_owned(),
            updated_at: "2024-01-03T00:00:00.000Z".to_owned(),
            source: folia_sync::SyncedThemeSource::Manual,
        },
        ThemeSyncRegistryRecord {
            fingerprint: "a".to_owned(),
            cache_key: "ka".to_owned(),
            updated_at: "2024-01-01T00:00:00.000Z".to_owned(),
            source: folia_sync::SyncedThemeSource::Fallback,
        },
    ];
    assert_eq!(
        get_local_theme_registry_signature(&records),
        fixture().get("registrySignature").and_then(Value::as_str).unwrap()
    );
}

#[test]
fn bucket_theme_and_watermark_comparisons_match_upstream() {
    let fixture = fixture();
    for row in fixture.get("bucketEquality").and_then(Value::as_array).unwrap() {
        let left: SyncThemeBucketSummary = serde_json::from_value(row.get("left").cloned().unwrap()).unwrap();
        let right: SyncThemeBucketSummary = serde_json::from_value(row.get("right").cloned().unwrap()).unwrap();
        assert_eq!(
            are_theme_buckets_equal(&left, &right),
            row.get("output").and_then(Value::as_bool).unwrap(),
            "{row}"
        );
    }
    for row in fixture.get("themeEquality").and_then(Value::as_array).unwrap() {
        assert_eq!(
            are_dual_themes_equal(row.get("left").unwrap(), row.get("right").unwrap()),
            row.get("output").and_then(Value::as_bool).unwrap(),
            "{row}"
        );
    }
    for row in fixture.get("watermarkFresh").and_then(Value::as_array).unwrap() {
        let watermark: Option<ThemeSyncWatermark> =
            serde_json::from_value(row.get("watermark").cloned().unwrap()).unwrap();
        let state = row.get("state").unwrap();
        assert_eq!(
            is_theme_watermark_fresh(
                watermark.as_ref(),
                state.get("themesUpdatedAt").and_then(Value::as_str),
                state.get("themeCount").and_then(Value::as_i64).unwrap(),
                row.get("sig").and_then(Value::as_str).unwrap(),
            ),
            row.get("output").and_then(Value::as_bool).unwrap(),
            "{row}"
        );
    }
}
