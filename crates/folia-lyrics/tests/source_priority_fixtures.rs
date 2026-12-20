use folia_lyrics::{build_lyric_source_order, migrate_preferred_lyric_source};
use serde_json::{json, Value};

#[test]
fn source_priority_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sourcepriority-fixture.json")).unwrap();
    let ids = fixture["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect::<Vec<_>>();
    for (key, preferred) in [
        ("default", None),
        ("kugou", Some("kugou")),
        ("amll", Some("amll")),
        ("spotify", Some("spotify")),
        ("folium.mod.lyrics", Some("folium.mod.lyrics")),
        ("netease", Some("netease")),
    ] {
        assert_eq!(build_lyric_source_order(preferred, &ids), fixture["orders"][key].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect::<Vec<_>>(), "{key}");
    }
    for row in fixture["migrations"].as_array().unwrap() {
        assert_eq!(
            migrate_preferred_lyric_source(&row["versioned"], &row["legacy"]),
            row["out"].as_str().unwrap(),
            "versioned={} legacy={}", row["versioned"], row["legacy"]
        );
    }
    assert_eq!(migrate_preferred_lyric_source(&json!(null), &json!(null)), "qq");
}
