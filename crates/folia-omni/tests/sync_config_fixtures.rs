use folia_omni::{get_sync_config, get_sync_status, is_sync_configured, save_sync_config, set_sync_status};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn harness() -> (Arc<Mutex<HashMap<String, String>>>, Arc<Mutex<Vec<String>>>) {
    (Arc::new(Mutex::new(HashMap::new())), Arc::new(Mutex::new(Vec::new())))
}

fn reader(store: Arc<Mutex<HashMap<String, String>>>) -> impl Fn(&str) -> Option<String> {
    move |key| store.lock().unwrap().get(key).cloned()
}

fn writer(store: Arc<Mutex<HashMap<String, String>>>) -> impl Fn(&str, &str) {
    move |key, value| {
        store.lock().unwrap().insert(key.to_owned(), value.to_owned());
    }
}

fn emitter(events: Arc<Mutex<Vec<String>>>) -> impl Fn(&str) {
    move |event| events.lock().unwrap().push(event.to_owned())
}

#[test]
fn sync_config_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/sync-config-fixture.json")).unwrap();
    let (store, events) = harness();
    assert_eq!(get_sync_config(reader(store.clone())), fixture["defaultConfig"]);
    store.lock().unwrap().insert(
        "folia_sync_config_v1".into(),
        json!({"enabled":1,"workerBaseUrl":"  https://sync/  ","authToken":"  token  ","provider":"evil","extra":"kept?"}).to_string(),
    );
    assert_eq!(get_sync_config(reader(store.clone())), fixture["storedConfig"]);
    store.lock().unwrap().insert("folia_sync_config_v1".into(), "{bad json".into());
    assert_eq!(get_sync_config(reader(store.clone())), fixture["badJsonConfig"]);

    save_sync_config(
        &json!({"provider":"anything","enabled":true,"workerBaseUrl":" https://x/// ","authToken":" abc "}),
        writer(store.clone()),
        emitter(events.clone()),
    );
    assert_eq!(store.lock().unwrap().get("folia_sync_config_v1").unwrap(), fixture["savedValue"].as_str().unwrap());

    let matrix: Vec<bool> = [
        json!({"enabled":true,"workerBaseUrl":"u","authToken":"t"}),
        json!({"enabled":true,"workerBaseUrl":"","authToken":"t"}),
        json!({"enabled":true,"workerBaseUrl":"u","authToken":""}),
        json!({"enabled":false,"workerBaseUrl":"u","authToken":"t"}),
    ]
    .iter()
    .map(is_sync_configured)
    .collect();
    assert_eq!(serde_json::to_value(matrix).unwrap(), fixture["configuredMatrix"]);

    store.lock().unwrap().insert(
        "folia_sync_status_v1".into(),
        json!({"state":"running","lastSyncAt":10,"lastError":"old"}).to_string(),
    );
    assert_eq!(get_sync_status(reader(store.clone())), fixture["statusBefore"]);
    set_sync_status(&json!({"lastError":null}), reader(store.clone()), writer(store.clone()), emitter(events.clone()));
    assert_eq!(get_sync_status(reader(store.clone())), fixture["statusAfter"]);
    assert_eq!(store.lock().unwrap().get("folia_sync_status_v1").unwrap(), fixture["statusStored"].as_str().unwrap());
    assert_eq!(serde_json::to_value(events.lock().unwrap().clone()).unwrap(), fixture["events"]);
}
