use folia_mods::{can_uninstall, primary_action_of};
use serde_json::{Value, json};

#[test]
fn mod_actions_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/modactions-fixture.json")).expect("fixture");
    let inputs = vec![
        json!({"awesome":{"url":"https://example.test/repo"}}),
        json!({"awesome":{"url":"https://example.test/repo"},"awesomeRelease":{"version":"1"}}),
        json!({"awesome":{"url":"https://example.test/repo"},"awesomeRelease":{"version":"1"}}),
        json!({"installed":{"uninstallable":true},"hasUpdate":true}),
        json!({"installed":{"uninstallable":true},"rangeExpired":true}),
        json!({"installed":{"uninstallable":true}}),
        json!({"market":{"hostRange":"too-old","folia":">=3"}}),
        json!({"market":{"hostRange":"invalid","folia":null}}),
        json!({"market":{"communityBlocked":true}}),
        json!({"awesomeRelease":{"communityBlocked":true}}),
        json!({}),
    ];
    let busy = [false, false, true, false, false, false, false, false, false, false, false];
    let rows: Vec<_> = inputs.iter().zip(busy).map(|(item, busy)| primary_action_of(item, busy)).collect();
    assert_eq!(json!(rows), fixture["rows"]);
    let uninstall_inputs = [json!({}), json!({"installed":{}}), json!({"installed":{"uninstallable":false}}), json!({"installed":{"uninstallable":true}})];
    let uninstall: Vec<_> = uninstall_inputs.iter().map(can_uninstall).collect();
    assert_eq!(json!(uninstall), fixture["uninstall"]);
}
