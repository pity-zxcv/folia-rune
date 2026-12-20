use folia_mods::{
    folium_custom_capability_matches, folium_source_capability_members, folium_source_capability_versions,
    folium_source_required_members, is_folium_standard_capability, parse_folium_capability_key, supports_folium_capability,
};
use serde_json::Value;

#[test]
fn source_capabilities_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-capabilities-fixture.json")).expect("fixture");
    assert_eq!(folium_source_capability_versions(), fixture["versions"]);
    assert_eq!(folium_source_capability_members(), fixture["members"]);
    assert_eq!(folium_source_required_members(), fixture["required"]);
    for row in fixture["custom"].as_array().expect("custom") {
        assert_eq!(folium_custom_capability_matches(row[0].as_str().expect("key")), row[1]);
    }
    for row in fixture["parsed"].as_array().expect("parsed") {
        let actual = parse_folium_capability_key(row[0].as_str().expect("key"));
        if row[1].is_null() { assert_eq!(actual, None); } else {
            let actual = actual.expect("key");
            assert_eq!(actual.id, row[1]["id"]);
            assert_eq!(actual.version, row[1]["version"].as_u64().expect("version"));
        }
    }
    for row in fixture["standard"].as_array().expect("standard") {
        assert_eq!(is_folium_standard_capability(row[0].as_str().expect("id")), row[1]);
    }
    for row in fixture["supports"].as_array().expect("supports") {
        assert_eq!(supports_folium_capability(row[0].as_str().expect("id"), row[1].as_u64().expect("version")), row[2]);
    }
}
