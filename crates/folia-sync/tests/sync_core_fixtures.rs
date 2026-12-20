use folia_sync::{
    ThemeBucketInput, build_theme_bucket_summaries, fallback_ai_dual_theme, get_theme_bucket_id, hash_sync_string,
    is_sync_configured, normalize_config, normalized_config_for_storage, parse_sync_library_export_bundle,
    parse_sync_remote_state, parse_sync_theme_manifest, parse_synced_settings_record, parse_synced_theme_record,
    sanitize_dual_theme,
};
use serde_json::{Value, json};

static EMPTY_ARRAY: Vec<Value> = Vec::new();

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/sync-core-fixtures.json")).unwrap_or(Value::Null)
}

fn as_case<'a>(cases: &'a Value, index: usize) -> (&'a str, &'a Value, &'a Value) {
    let case = cases.get(index).and_then(Value::as_array).unwrap_or(&EMPTY_ARRAY);
    let name = case.first().and_then(Value::as_str).unwrap_or("<missing>");
    let input = case.get(1).unwrap_or(&Value::Null);
    let output = case.get(2).unwrap_or(&Value::Null);
    (name, input, output)
}

fn assert_parse_matches<F, T>(cases: &Value, parse: F)
where
    F: Fn(&Value) -> Option<T>,
    T: serde::Serialize,
{
    for index in 0..cases.as_array().map_or(0, Vec::len) {
        let (name, input, expected) = as_case(cases, index);
        let parsed = parse(input);
        if expected.is_null() {
            assert!(parsed.is_none(), "{name}: expected rejection");
        } else {
            let parsed = parsed.unwrap_or_else(|| panic!("{name}: expected accepted"));
            let actual = serde_json::to_value(parsed).unwrap_or(Value::Null);
            assert_eq!(&actual, expected, "{name}");
        }
    }
}

#[test]
fn utf16_hash_and_buckets_match_upstream() {
    let fixture = fixture();
    for row in fixture.get("hashes").and_then(Value::as_array).unwrap_or(&EMPTY_ARRAY) {
        let input = row.get("input").and_then(Value::as_str).unwrap_or_default();
        assert_eq!(hash_sync_string(input), row.get("hash").and_then(Value::as_u64).unwrap_or_default() as u32);
        assert_eq!(get_theme_bucket_id(input), row.get("bucket").and_then(Value::as_u64).unwrap_or_default() as usize);
    }
}

#[test]
fn merkle_bucket_summaries_match_upstream() {
    let fixture = fixture();
    let records = [
        ("alpha", "2025-01-01T00:00:00.000Z"),
        ("beta", "2025-01-03T00:00:00.000Z"),
        ("alpha", "2025-01-02T00:00:00.000Z"),
        ("emoji-🚀", "2024-12-31T23:59:59.999Z"),
        ("nul\0inside", "not-a-date"),
    ]
    .into_iter()
    .map(|(fingerprint, updated_at)| ThemeBucketInput {
        fingerprint: fingerprint.to_owned(),
        updated_at: updated_at.to_owned(),
    })
    .collect::<Vec<_>>();
    let actual = serde_json::to_value(build_theme_bucket_summaries(&records)).unwrap_or(Value::Null);
    assert_eq!(&actual, fixture.get("bucketSummaries").unwrap_or(&Value::Null));
}

#[test]
fn settings_schema_matches_upstream_cases() {
    let fixture = fixture();
    assert_parse_matches(fixture.get("settingsCases").unwrap_or(&Value::Null), parse_synced_settings_record);
}

#[test]
fn theme_schema_and_sanitizer_match_upstream_cases() {
    let fixture = fixture();
    assert_parse_matches(fixture.get("themeCases").unwrap_or(&Value::Null), parse_synced_theme_record);
    let loose_input = fixture
        .get("themeCases")
        .and_then(Value::as_array)
        .and_then(|cases| cases.first())
        .and_then(Value::as_array)
        .and_then(|case| case.get(1))
        .and_then(|input| input.get("theme"))
        .unwrap_or(&Value::Null);
    let actual = serde_json::to_value(sanitize_dual_theme(loose_input)).unwrap_or(Value::Null);
    assert_eq!(&actual, fixture.get("sanitizedLooseTheme").unwrap_or(&Value::Null));

    let fallback = serde_json::to_value(fallback_ai_dual_theme()).unwrap_or(Value::Null);
    assert_eq!(&fallback, fixture.get("fallbackTheme").unwrap_or(&Value::Null));
}

#[test]
fn remote_state_manifest_and_bundle_match_upstream_cases() {
    let fixture = fixture();
    assert_parse_matches(fixture.get("stateCases").unwrap_or(&Value::Null), parse_sync_remote_state);
    assert_parse_matches(fixture.get("manifestCases").unwrap_or(&Value::Null), parse_sync_theme_manifest);

    let bundle_case = fixture.get("bundle").and_then(Value::as_array).unwrap_or(&EMPTY_ARRAY);
    let input = bundle_case.first().unwrap_or(&Value::Null);
    let expected = bundle_case.get(1).unwrap_or(&Value::Null);
    let parsed = parse_sync_library_export_bundle(input).unwrap_or_else(|| panic!("bundle should parse"));
    let actual = serde_json::to_value(parsed).unwrap_or(Value::Null);
    assert_eq!(&actual, expected);
}

#[test]
fn sync_config_normalization_matches_upstream_rules() {
    let stored = json!({
        "enabled": "false",
        "workerBaseUrl": "  https://sync.example.com/  ",
        "authToken": " token ",
        "provider": "ignored"
    });
    let normalized = normalize_config(&stored);
    assert!(normalized.enabled);
    assert_eq!(normalized.provider, "sync-server");
    assert_eq!(normalized.worker_base_url, "https://sync.example.com/");
    assert_eq!(normalized.auth_token, "token");

    let stored_shape = normalized_config_for_storage(&normalized);
    assert_eq!(stored_shape.worker_base_url, "https://sync.example.com");
    assert!(is_sync_configured(&stored_shape));
    let disabled = normalize_config(&json!({"enabled": false, "workerBaseUrl": "x", "authToken": "y"}));
    assert!(!is_sync_configured(&disabled));
}

#[test]
fn archive_round_trip_preserves_validated_bundle() {
    use folia_sync::{create_sync_library_zip, read_sync_library_zip};
    let fixture = fixture();
    let bundle_input =
        fixture.get("bundle").and_then(Value::as_array).and_then(|case| case.first()).unwrap_or(&Value::Null);
    let bundle = parse_sync_library_export_bundle(bundle_input).unwrap_or_else(|| panic!("bundle should parse"));
    let zip = create_sync_library_zip(&bundle).unwrap_or_else(|_| panic!("zip should write"));
    let read = read_sync_library_zip(&zip).unwrap_or_else(|_| panic!("zip should read"));
    assert_eq!(read, bundle);
}
