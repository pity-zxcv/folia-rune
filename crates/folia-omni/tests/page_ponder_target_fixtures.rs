use folia_omni::resolve_page_ponder_target;
use serde_json::Value;

#[test]
fn page_ponder_target_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/page-target-fixture.json")).unwrap();
    for view_row in fixture.as_array().unwrap() {
        let view = view_row[0].as_str().unwrap();
        for row in view_row[1].as_array().unwrap() {
            let scope = row[0].as_str();
            let expected = row[1].as_str().map(str::to_owned);
            assert_eq!(resolve_page_ponder_target(view, scope), expected, "{view} / {scope:?}");
        }
    }
}
