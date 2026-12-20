use folia_mods::folium_event_types;
use serde_json::Value;

#[test]
fn folium_event_types_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-eventtypes-fixture.json")).expect("fixture");
    assert_eq!(folium_event_types(), fixture);
}
