use folia_sync::{
    create_netease_song_id_fingerprint, create_song_sync_fingerprint, create_song_sync_fingerprint_candidates,
};
use serde_json::Value;

#[test]
fn netease_id_fingerprints_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sync-fingerprint-fixtures.json")).unwrap();
    for row in fixture.get("neteaseIds").and_then(Value::as_array).unwrap() {
        let input = row.get("input").unwrap_or(&Value::Null);
        assert_eq!(
            create_netease_song_id_fingerprint(input),
            row.get("output").and_then(Value::as_str).map(str::to_owned),
            "{row}"
        );
    }
}

#[test]
fn song_fingerprints_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sync-fingerprint-fixtures.json")).unwrap();
    for row in fixture.get("songs").and_then(Value::as_array).unwrap() {
        let input = row.get("input").filter(|input| !input.is_null());
        assert_eq!(
            create_song_sync_fingerprint(input),
            row.get("fingerprint").and_then(Value::as_str).map(str::to_owned),
            "{row}"
        );
        let expected: Vec<String> = serde_json::from_value(row.get("candidates").cloned().unwrap()).unwrap();
        assert_eq!(create_song_sync_fingerprint_candidates(input), expected, "{row}");
    }
}
