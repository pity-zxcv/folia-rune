use folia_core::{PonderIndexGroup, filter_ponder_index};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Serialize)]
struct Target {
    id: String,
    text: String,
}

fn target(id: &str, text: &str) -> Target {
    Target { id: id.into(), text: text.into() }
}

fn groups() -> Vec<PonderIndexGroup<Target>> {
    vec![
        PonderIndexGroup {
            category: "player".into(),
            targets: vec![target("a", "Play Control"), target("b", "Queue List")],
        },
        PonderIndexGroup {
            category: "home".into(),
            targets: vec![target("c", "Wall Cards"), target("d", "Search Field")],
        },
        PonderIndexGroup { category: "settings".into(), targets: vec![target("e", "Other")] },
    ]
}

#[test]
fn ponder_index_filter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-index-fixture.json")).unwrap();
    for case in fixture.as_array().unwrap() {
        let input = &case["input"];
        let seen: HashSet<String> =
            input["seen"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        let actual = filter_ponder_index(
            &groups(),
            input["filter"].as_str().unwrap(),
            input["query"].as_str().unwrap(),
            &seen,
            |target| target.id.clone(),
            |target| target.text.clone(),
        );
        let actual_json = json!(
            actual.iter().map(|group| json!({"category":group.category,"targets":group.targets})).collect::<Vec<_>>()
        );
        assert_eq!(actual_json, case["result"]);
    }
}
