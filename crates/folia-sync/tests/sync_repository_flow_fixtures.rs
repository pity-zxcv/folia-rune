use std::collections::HashMap;

use folia_sync::{
    SyncedThemeRecord, SyncedThemeSource, ThemeSyncPlanInput, ThemeSyncRegistryRecord, build_theme_bucket_summaries,
    plan_missing_local_theme_sync, sanitize_dual_theme,
};
use serde_json::{Value, json};

fn valid_theme(accent: &str) -> Value {
    let side = json!({
        "backgroundColor": "#111", "primaryColor": "#fff", "accentColor": accent,
        "secondaryColor": "#333", "fontStyle": "sans", "animationIntensity": "normal",
        "wordColors": [], "lyricsIcons": [], "name": "", "description": ""
    });
    let mut light = side.clone();
    light["backgroundColor"] = json!("#eee");
    json!({ "dark": side, "light": light })
}

fn record(fingerprint: &str, updated_at: &str, source: SyncedThemeSource, accent: &str) -> SyncedThemeRecord {
    SyncedThemeRecord {
        fingerprint: fingerprint.to_owned(),
        theme: sanitize_dual_theme(&valid_theme(accent)),
        updated_at: updated_at.to_owned(),
        source,
    }
}

fn local(fingerprint: &str, updated_at: &str, source: SyncedThemeSource) -> ThemeSyncRegistryRecord {
    ThemeSyncRegistryRecord {
        fingerprint: fingerprint.to_owned(),
        cache_key: format!("cache-{fingerprint}"),
        updated_at: updated_at.to_owned(),
        source,
    }
}

fn fixture_rows() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures/sync-repository-flow-fixtures.json")).unwrap()
}

fn semantic(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or(Value::Null, |number| json!(number)),
        Value::Array(values) => Value::Array(values.iter().map(semantic).collect()),
        Value::Object(values) => {
            Value::Object(values.iter().map(|(key, value)| (key.clone(), semantic(value))).collect())
        }
        _ => value.clone(),
    }
}

#[test]
fn no_diff_plan_matches_upstream_flow() {
    let fixture = &fixture_rows()[0];
    let local = local("fp-same", "2024-01-01T00:00:00.000Z", SyncedThemeSource::Manual);
    let buckets = build_theme_bucket_summaries(&[folia_sync::ThemeBucketInput {
        fingerprint: local.fingerprint.clone(),
        updated_at: local.updated_at.clone(),
    }]);
    let output = plan_missing_local_theme_sync(&ThemeSyncPlanInput {
        configured: true,
        remote_themes_updated_at: Some("remote-state".to_owned()),
        remote_theme_count: 0,
        watermark: None,
        local_records: vec![local],
        remote_buckets: buckets,
        remote_records: Vec::new(),
        cache_themes: HashMap::new(),
    });
    assert_eq!(
        output.uploaded_count,
        fixture.get("output").unwrap().get("uploadedCount").and_then(Value::as_u64).unwrap() as usize
    );
    assert_eq!(output.downloaded_count, 0);
    assert_eq!(output.checked_local_theme_count, 1);
    assert_eq!(output.diff_bucket_count, 0);
    assert!(output.skipped_remote_theme_scan);
    let watermark = serde_json::to_value(output.watermark_write.unwrap()).unwrap();
    let stored = fixture.get("storage").unwrap().get("folia_sync_theme_watermark_v1").and_then(Value::as_str).unwrap();
    assert_eq!(semantic(&watermark), semantic(&serde_json::from_str::<Value>(stored).unwrap()));
}

#[test]
fn mixed_diff_plan_matches_upstream_flow() {
    let fixture = &fixture_rows()[1];
    let locals = vec![
        local("fp-upload", "2024-01-05T00:00:00.000Z", SyncedThemeSource::Auto),
        local("fp-localnewer", "2024-01-06T00:00:00.000Z", SyncedThemeSource::Edited),
        local("fp-conflict", "2024-01-01T00:00:00.000Z", SyncedThemeSource::Manual),
    ];
    let remote_records = vec![
        record("fp-download", "2024-01-04T00:00:00.000Z", SyncedThemeSource::Auto, "#abc"),
        record("fp-conflict", "2024-01-04T00:00:00.000Z", SyncedThemeSource::Fallback, "#def"),
        record("fp-localnewer", "2024-01-01T00:00:00.000Z", SyncedThemeSource::Manual, "#123"),
    ];
    let remote_buckets = build_theme_bucket_summaries(
        &remote_records
            .iter()
            .map(|record| folia_sync::ThemeBucketInput {
                fingerprint: record.fingerprint.clone(),
                updated_at: record.updated_at.clone(),
            })
            .collect::<Vec<_>>(),
    );
    let cache_themes = locals.iter().map(|record| (record.cache_key.clone(), valid_theme("#222"))).collect();
    let output = plan_missing_local_theme_sync(&ThemeSyncPlanInput {
        configured: true,
        remote_themes_updated_at: Some("remote-state".to_owned()),
        remote_theme_count: remote_records.len() as i64,
        watermark: None,
        local_records: locals,
        remote_buckets,
        remote_records,
        cache_themes,
    });
    let expected_output = fixture.get("output").unwrap();
    assert_eq!(output.uploaded_count, expected_output.get("uploadedCount").and_then(Value::as_u64).unwrap() as usize);
    assert_eq!(
        output.downloaded_count,
        expected_output.get("downloadedCount").and_then(Value::as_u64).unwrap() as usize
    );
    assert_eq!(
        output.checked_local_theme_count,
        expected_output.get("checkedLocalThemeCount").and_then(Value::as_u64).unwrap() as usize
    );
    assert_eq!(
        output.diff_bucket_count,
        expected_output.get("diffBucketCount").and_then(Value::as_u64).unwrap() as usize
    );
    assert_eq!(
        output.skipped_remote_theme_scan,
        expected_output.get("skippedRemoteThemeScan").and_then(Value::as_bool).unwrap()
    );
    assert_eq!(output.diff_bucket_ids, vec![128, 130, 198, 199]);

    let expected_uploads = fixture.get("calls").unwrap().get("putThemes").unwrap().clone();
    assert_eq!(semantic(&serde_json::to_value(&output.upload_batches).unwrap()), semantic(&expected_uploads));
    let actual_saves = output
        .downloads
        .iter()
        .map(|(cache_key, theme, _)| json!([cache_key, serde_json::to_value(theme).unwrap()]))
        .collect::<Vec<_>>();
    assert_eq!(
        semantic(&Value::Array(actual_saves)),
        semantic(&fixture.get("calls").unwrap().get("saves").unwrap().clone())
    );
    let actual_upserts = output.registry_upserts.clone();
    let expected_upserts = fixture.get("calls").unwrap().get("upserts").unwrap().get(0).cloned().unwrap();
    assert_eq!(semantic(&serde_json::to_value(actual_upserts).unwrap()), semantic(&expected_upserts));
}
