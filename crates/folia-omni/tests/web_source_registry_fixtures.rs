use folia_omni::{WebSource, register_web_sources};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[test]
fn web_source_registration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/web-index-fixture.json")).unwrap();
    let ids: Vec<String> =
        fixture["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect();
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let sources: Vec<WebSource> = ids
        .iter()
        .map(|id| {
            let calls = calls.clone();
            let id_owned = id.clone();
            WebSource::new(id, move || calls.lock().unwrap().push(id_owned.clone()))
        })
        .collect();
    let returned = register_web_sources(&sources);
    assert_eq!(json!(returned), fixture["returned"]);
    assert_eq!(json!(calls.lock().unwrap().clone()), fixture["calls"]);
}
