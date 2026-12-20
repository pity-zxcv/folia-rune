use folia_mods::{folium_entry_notice_words, folium_kind_names, folium_kinds, folium_mount_name};
use serde_json::Value;

#[test]
fn folium_kinds_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-kinds-fixture.json")).expect("fixture");
    assert_eq!(folium_kinds(), fixture["kinds"]);
    assert_eq!(serde_json::json!(folium_kind_names()), fixture["names"]);
    assert_eq!(folium_entry_notice_words(), fixture["notice"]);
    for row in fixture["lookups"].as_array().expect("lookups") {
        let kind = row[0].as_str().expect("kind");
        let words = row[1].as_str().expect("words");
        assert_eq!(folium_mount_name(kind, words).ok().as_deref(), row[3].as_str());
    }
    assert_eq!(folium_mount_name("commands", "settings").expect_err("no mount"), "kinds.ts: commands has no container with the words \"settings\"");
}
