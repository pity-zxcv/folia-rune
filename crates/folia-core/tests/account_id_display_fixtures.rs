use folia_core::short_account_id;
use serde_json::Value;

#[test]
fn account_id_display_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/account-id-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let id = row["id"].as_str().unwrap();
        assert_eq!(short_account_id(id, None), row["def"].as_str().unwrap());
        assert_eq!(short_account_id(id, Some(5)), row["five"].as_str().unwrap());
    }
}
