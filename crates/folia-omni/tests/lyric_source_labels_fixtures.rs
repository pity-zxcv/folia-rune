use folia_lyrics::LyricSourceRegistry;
use folia_omni::{
    get_amll_db_platform_label, get_lyric_provider_label, get_lyric_provider_preference_label,
    get_online_lyric_source_label, get_song_native_lyric_provider_source,
};
use serde_json::Value;

fn optional_string(value: Option<&Value>) -> Option<&str> {
    value.filter(|value| !value.is_null()).and_then(Value::as_str)
}
fn translate(key: &str) -> String {
    if key == "lyricProvider.amll" { "AMLLDB".to_owned() } else { String::new() }
}

#[test]
fn lyric_source_labels_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sourcelabels-fixture.json")).unwrap();
    let registry = LyricSourceRegistry::new();
    for row in fixture["amll"].as_array().unwrap() {
        assert_eq!(
            get_amll_db_platform_label(&registry, optional_string(row.get("platform")), &translate),
            row["out"].as_str().unwrap()
        );
    }
    for row in fixture["provider"].as_array().unwrap() {
        assert_eq!(
            get_lyric_provider_label(
                &registry,
                optional_string(row.get("source")),
                optional_string(row.get("platform")),
                &translate,
            ),
            row["out"].as_str().unwrap()
        );
    }
    for row in fixture["preference"].as_array().unwrap() {
        if let (Some(source), Some(expected)) = (optional_string(row.get("source")), optional_string(row.get("out"))) {
            assert_eq!(get_lyric_provider_preference_label(&registry, source, &translate), expected);
        }
    }
    for row in fixture["native"].as_array().unwrap() {
        let song = row.get("song").filter(|value| !value.is_null());
        let expected = optional_string(row.get("out"));
        assert_eq!(get_song_native_lyric_provider_source(&registry, song), expected, "native");
    }
    for row in fixture["online"].as_array().unwrap() {
        let song = row.get("song").filter(|value| !value.is_null());
        let matched = row.get("matched").filter(|value| !value.is_null());
        assert_eq!(
            get_online_lyric_source_label(&registry, song, matched, row["providerLabel"].as_str().unwrap(), &translate),
            row["out"].as_str().unwrap(),
            "online"
        );
    }
}
