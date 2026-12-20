use folia_mods::folium_source_member_destinations;
use serde_json::Value;

#[test]
fn source_member_destinations_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-members-fixture.json")).expect("fixture");
    assert_eq!(*folium_source_member_destinations(), fixture);
}
