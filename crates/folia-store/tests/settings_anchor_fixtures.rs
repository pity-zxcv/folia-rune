use folia_store::{SETTINGS_ANCHOR_SECTIONS, settings_anchor_subview};
use serde_json::Value;
use std::collections::BTreeMap;

#[test]
fn settings_anchor_model_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/settings-anchor-fixture.json")).unwrap();
    let actual: BTreeMap<&&str, &&str> = SETTINGS_ANCHOR_SECTIONS.iter().map(|(id, section)| (id, section)).collect();
    let expected: BTreeMap<String, String> = serde_json::from_value(fixture["section"].clone()).unwrap();
    assert_eq!(actual.len(), expected.len());
    for (id, section) in expected {
        assert_eq!(SETTINGS_ANCHOR_SECTIONS.iter().find(|(candidate, _)| *candidate == id).unwrap().1, section);
    }
    for call in fixture["calls"].as_array().unwrap() {
        let id = call[0].as_str().unwrap();
        assert_eq!(settings_anchor_subview(id), Some(call[1].as_str().unwrap()));
    }
    assert_eq!(settings_anchor_subview("not-an-anchor"), None);
}
