use folia_omni::{PersonalFmCatalog, PersonalFmModeStore, default_personal_fm_catalog_ref};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn mode_entry(id: &str) -> folia_omni::PersonalFmModeEntry {
    folia_omni::PersonalFmModeEntry {
        id: id.to_owned(),
        label_key: format!("k.{id}"),
        label_fallback: id.to_owned(),
        keywords: vec![],
    }
}

fn scene_entry(id: &str) -> folia_omni::PersonalFmSceneEntry {
    folia_omni::PersonalFmSceneEntry {
        id: id.to_owned(),
        category: "mood".to_owned(),
        label_key: format!("s.{id}"),
        label_fallback: id.to_owned(),
        keywords: vec![],
    }
}

fn custom_catalog() -> Arc<PersonalFmCatalog> {
    Arc::new(PersonalFmCatalog {
        name: None,
        modes: vec![mode_entry("DEFAULT"), mode_entry("FAMILIAR"), mode_entry("SCENE_RCMD")],
        scenes: vec![scene_entry("CUSTOM")],
        categories: vec![],
    })
}

#[test]
fn personal_fm_mode_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/personal-fm-store-fixture.json")).unwrap();
    let stored = Arc::new(Mutex::new(HashMap::from([
        ("folia.personalFm.selection".to_owned(), "{\"mode\":\"FAMILIAR\",\"scene\":\"IGNORED\"}".to_owned()),
        (
            "folia.personalFm.providerSelections".to_owned(),
            "{\"good\":{\"mode\":\"SCENE_RCMD\",\"scene\":\"SLEEP_HELP\"},\"badMode\":{\"mode\":\"BAD\",\"scene\":null},\"badScene\":{\"mode\":\"SCENE_RCMD\",\"scene\":3},\"long\":{\"mode\":\"EXPLORE\",\"scene\":null}}".to_owned(),
        ),
    ])));
    let writes = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let read_storage = {
        let stored = stored.clone();
        Arc::new(move |key: &str, fallback: &str| {
            stored.lock().unwrap().get(key).cloned().unwrap_or_else(|| fallback.to_owned())
        })
    };
    let write_storage = {
        let stored = stored.clone();
        let writes = writes.clone();
        Arc::new(move |key: &str, value: &str| {
            writes.lock().unwrap().push((key.to_owned(), value.to_owned()));
            stored.lock().unwrap().insert(key.to_owned(), value.to_owned());
        })
    };
    let mut store = PersonalFmModeStore::new(read_storage, write_storage);
    let mut output = json!({
        "initial": {
            "selection": store.selection,
            "providerSelections": store.provider_selections,
            "providerGood": store.get_personal_fm_selection(Some("good")),
        },
        "writesAfterLoad": writes.lock().unwrap().clone(),
    });

    let catalog = custom_catalog();
    output["startNoCatalog"] =
        json!(store.start_station("p", "station-a", &json!({"mode":"SCENE_RCMD","scene":"CUSTOM"})));
    output["afterStartNoCatalog"] = json!(store.stations);
    output["runsAfterStart"] = json!(store.select_fm_run("p"));
    store.set_station_catalog("p", "station-a", catalog.clone());
    output["stationAfterCatalog"] = json!(store.stations.get("p"));
    output["catalogRead"] =
        json!(store.select_station_catalog("p", "station-a").is_some_and(|known| Arc::ptr_eq(&known, &catalog)));
    output["setStation"] = json!(store.set_station_selection("p", &json!({"mode":"SCENE_RCMD","scene":"CUSTOM"})));
    output["stationAfterSet"] = json!(store.stations.get("p"));
    output["setStationMissing"] =
        json!(store.set_station_selection("missing", &json!({"mode":"FAMILIAR","scene":null})));
    output["endStationRunBefore"] = json!(store.select_fm_run("p"));
    store.end_station("p");
    output["afterEnd"] = json!({"stations":store.stations,"run":store.select_fm_run("p")});

    store.start_station("p", "station-a", &json!({"mode":"FAMILIAR","scene":null}));
    output["capture"] = json!(store.capture_active_stations(Some("p")));
    output["stationOptions"] = json!(store.get_station_request_options("p"));
    assert!(store.capture_active_stations(Some("missing")).is_none());
    output["resetBefore"] = json!(store.stations);
    store.reset_station_selections();
    output["resetAfter"] = json!(store.stations);
    store.end_station("p");
    store.restore_active_stations(&json!({"p":"station-a","bad":4,"":"empty"}));
    output["restored"] = json!(store.stations);

    store.set_catalog("defaultish", default_personal_fm_catalog_ref());
    output["providerDefaultCatalogResult"] =
        json!(store.set_provider_selection("defaultish", &json!({"mode":"EXPLORE","scene":null})));
    output["legacyAfterDefaultCatalog"] = json!(store.selection);
    output["noCatalogResult"] = json!(store.set_provider_selection("none", &json!({"mode":"EXPLORE","scene":null})));
    output["noCatalogState"] = json!(store.provider_selections.get("none"));
    store.set_catalog("custom", catalog);
    output["providerCustomResult"] =
        json!(store.set_provider_selection("custom", &json!({"mode":"SCENE_RCMD","scene":"CUSTOM"})));
    output["providerCustomState"] = json!(store.provider_selections.get("custom"));
    let mut replacement = (*custom_catalog()).clone();
    replacement.scenes.clear();
    store.set_catalog("custom", Arc::new(replacement));
    output["providerAfterCatalogReplacement"] = json!(store.provider_selections.get("custom"));
    output["requestOptions"] = json!(store.get_personal_fm_request_options(Some("custom")));
    output["writes"] = json!(writes.lock().unwrap().clone());
    assert_eq!(output, fixture);
}
