use folia_mods::RecommendedModNameController;
use serde_json::{Value, json};

#[test]
fn recommended_mod_name_matches_upstream_hook_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/recommended-mod-name-fixture.json")).unwrap();
    let mut controller = RecommendedModNameController::new();
    assert!(controller.apply_awesome(None, None, false).is_none());
    assert_eq!(fixture[0][1], json!({"log":[null],"loads":0,"listeners":0}));

    let start = controller.apply_awesome(Some("awe"), None, false).unwrap();
    assert!(start.should_subscribe && start.should_load);
    assert_eq!(fixture[1][1], json!({"log":[],"loads":1,"listeners":1}));

    let catalog = json!({"awesome":[{"id":"awe","name":"Awesome Name"}]});
    assert_eq!(controller.catalog_changed("awe", Some(&catalog)), Some("Awesome Name".to_owned()));
    assert_eq!(fixture[2][1], json!({"log":["Awesome Name"]}));

    let start = controller.apply_awesome(Some("other"), Some(&catalog), false).unwrap();
    assert!(start.should_subscribe && !start.should_load);
    assert_eq!(controller.name, None);
    assert_eq!(fixture[3][1], json!({"log":[null],"loads":1}));

    let catalog = json!({"awesome":[{"id":"other","name":"Other Name"}]});
    assert_eq!(controller.catalog_changed("other", Some(&catalog)), Some("Other Name".to_owned()));
    assert_eq!(fixture[4][1], json!({"log":["Other Name"]}));
}
