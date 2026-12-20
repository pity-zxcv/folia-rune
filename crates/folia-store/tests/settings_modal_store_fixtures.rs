use folia_store::{GUIDE_STORAGE_KEY, PINNED_STORAGE_KEY, SettingsModalDeps, SettingsModalStore};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
fn state(store: &SettingsModalStore) -> Value {
    serde_json::to_value(store.state()).unwrap()
}

#[tokio::test]
async fn settings_modal_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/settings-modal-store-fixture.json")).unwrap();
    let stored = Arc::new(Mutex::new(HashMap::from([
        ("folia_app_language".to_owned(), "en".to_owned()),
        (PINNED_STORAGE_KEY.to_owned(), json!(["a", "a", "b"]).to_string()),
        (GUIDE_STORAGE_KEY.to_owned(), "v1".to_owned()),
    ])));
    let applied = Arc::new(Mutex::new(Vec::<String>::new()));
    let status = Arc::new(Mutex::new(Vec::<Value>::new()));
    let deps = SettingsModalDeps {
        read_language_preference: Arc::new(|| "en".to_owned()),
        apply_language_preference: {
            let applied = applied.clone();
            Arc::new(move |preference| {
                let applied = applied.clone();
                Box::pin(async move {
                    applied.lock().unwrap().push(preference.clone());
                    Ok(())
                })
            })
        },
        translate: Arc::new(|key, lng, language| format!("{}|{}|{}", key, lng.unwrap_or(""), language.unwrap_or(""))),
        set_status_info: {
            let status = status.clone();
            Arc::new(move |text| status.lock().unwrap().push(json!({"type":"info","text":text})))
        },
        read_storage: {
            let stored = stored.clone();
            Arc::new(move |key| stored.lock().unwrap().get(key).cloned())
        },
        write_storage: {
            let stored = stored.clone();
            Arc::new(move |key, value| {
                stored.lock().unwrap().insert(key.to_owned(), value.to_owned());
            })
        },
    };
    let store = SettingsModalStore::new(deps);
    assert_eq!(state(&store), fixture["initial"]);

    store.open_settings("help", None, None, None, None);
    assert_eq!(state(&store), fixture["afterOpenDefault"]);
    store.open_settings("options", Some("visualizer"), Some("subtitle"), Some("playerGeneral"), Some("row-a"));
    assert_eq!(state(&store), fixture["afterOpenAnchored"]);
    store.open_settings("options", Some("visualizer"), Some("subtitle"), Some("playerGeneral"), Some("row-a"));
    assert_eq!(state(&store), fixture["afterOpenSame"]);
    store.close_settings();
    assert_eq!(state(&store), fixture["afterClose"]);
    store.set_is_sub_settings_view_open(true);
    store.set_is_user_guide_modal_open(true);
    assert_eq!(state(&store), fixture["afterFlags"]);

    store.set_last_seen_guide_version("v2");
    assert_eq!(stored.lock().unwrap()[GUIDE_STORAGE_KEY], fixture["guideStored"].as_str().unwrap());
    let before = stored.lock().unwrap()[PINNED_STORAGE_KEY].clone();
    store.set_pinned_command_id(3, Some("x"));
    assert_eq!(
        stored.lock().unwrap()[PINNED_STORAGE_KEY] == before,
        fixture["invalidSlotUnchanged"].as_bool().unwrap()
    );
    store.set_pinned_command_id(1, Some("a"));
    assert_eq!(state(&store), fixture["afterPinned"]);
    assert_eq!(stored.lock().unwrap()[PINNED_STORAGE_KEY], fixture["pinnedStored"].as_str().unwrap());

    store.handle_set_app_language_preference("zh-CN").await.unwrap();
    assert_eq!(state(&store), fixture["afterLanguage"]);
    assert_eq!(serde_json::to_value(applied.lock().unwrap().clone()).unwrap(), fixture["applied"]);
    assert_eq!(serde_json::to_value(status.lock().unwrap().clone()).unwrap(), fixture["status"]);
    assert_eq!(stored.lock().unwrap()["folia_app_language"], fixture["languageStored"].as_str().unwrap());
    store.handle_set_app_language_preference("system").await.unwrap();
    assert_eq!(serde_json::to_value(status.lock().unwrap().clone()).unwrap(), fixture["statusAfterSystem"]);
}
