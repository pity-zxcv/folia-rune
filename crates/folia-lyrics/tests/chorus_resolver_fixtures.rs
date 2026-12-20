use folia_lyrics::resolve_provider_lyrics_chorus_json;
use serde_json::Value;

#[test]
fn provider_chorus_resolver_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/chorusresolver-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let fetch = match row.get("fetchMode").and_then(Value::as_str) {
            Some("success") => Some(Ok(row["fetchRanges"].as_array().cloned().unwrap_or_default())),
            Some("failure") => Some(Err(())),
            _ => None,
        };
        let randoms = [0.2, 0.7, 0.99, 1.0];
        let mut index = 0usize;
        let got = resolve_provider_lyrics_chorus_json(&row["providerResult"], fetch, move || {
            let value = randoms[index % randoms.len()];
            index += 1;
            value
        });
        assert_eq!(got, row["out"], "{}", row["name"]);
    }
}
