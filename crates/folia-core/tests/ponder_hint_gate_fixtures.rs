use folia_core::should_offer_ponder_hint;
use serde_json::Value;
use std::collections::HashSet;

#[test]
fn ponder_hint_gate_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-hint-fixture.json")).unwrap();
    for case in fixture.as_array().unwrap() {
        let input = &case["input"];
        let mut seen = HashSet::new();
        if input["seen"].as_bool().unwrap() {
            seen.insert("x".to_owned());
        }
        assert_eq!(
            should_offer_ponder_hint(
                input["visibility"].as_str().unwrap(),
                "x",
                &seen,
                input["blocking"].as_bool().unwrap(),
                input["inside"].as_bool().unwrap(),
                input["fine"].as_bool().unwrap(),
            ),
            case["result"].as_bool().unwrap(),
        );
    }
}
