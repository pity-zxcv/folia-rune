use folia_omni::{
    DEFAULT_PERSONAL_FM_CATALOG, DEFAULT_PERSONAL_FM_SELECTION, EMPTY_PERSONAL_FM_CATALOG, PERSONAL_FM_MODES,
    PERSONAL_FM_SCENE_CATEGORIES, PERSONAL_FM_SCENES, PersonalFmCatalog, PersonalFmCatalogName, PersonalFmSelection,
    PersonalFmStatusKind, get_personal_fm_open_picker_label, get_personal_fm_picker_title, get_personal_fm_scene_entry,
    get_personal_fm_selection_label, get_personal_fm_status_text, is_default_personal_fm_selection,
    is_same_personal_fm_selection, normalize_personal_fm_selection, personal_fm_entry_label,
    to_personal_fm_request_options,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/fm-modes-fixture.json")).unwrap()
}

fn fake_t(key: &str, fallback: Option<&str>) -> String {
    format!("T<{key}|{}>", fallback.unwrap_or(""))
}

fn i18n(_key: &str, fallback: &str, name: Option<&str>) -> String {
    match name {
        Some(name) => fallback.replace("{{name}}", name),
        None => fallback.to_owned(),
    }
}

fn custom_catalog() -> PersonalFmCatalog {
    PersonalFmCatalog {
        name: Some(PersonalFmCatalogName {
            label_key: "catalog.custom".to_owned(),
            label_fallback: "Custom Radio".to_owned(),
        }),
        modes: PERSONAL_FM_MODES[..2].to_vec(),
        scenes: PERSONAL_FM_SCENES[..2].to_vec(),
        categories: PERSONAL_FM_SCENE_CATEGORIES[..1].to_vec(),
    }
}

#[test]
fn personal_fm_catalogue_matches_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(serde_json::to_value(&*DEFAULT_PERSONAL_FM_SELECTION).unwrap(), fixture["defaultSelection"]);
    assert_eq!(serde_json::to_value(&*PERSONAL_FM_MODES).unwrap(), fixture["modes"]);
    assert_eq!(serde_json::to_value(&*PERSONAL_FM_SCENES).unwrap(), fixture["scenes"]);
    assert_eq!(serde_json::to_value(&*PERSONAL_FM_SCENE_CATEGORIES).unwrap(), fixture["categories"]);
    assert_eq!(PERSONAL_FM_MODES.len(), fixture["defaultCounts"]["modes"].as_u64().unwrap() as usize);
    assert_eq!(PERSONAL_FM_SCENES.len(), fixture["defaultCounts"]["scenes"].as_u64().unwrap() as usize);
    assert_eq!(PERSONAL_FM_SCENE_CATEGORIES.len(), fixture["defaultCounts"]["categories"].as_u64().unwrap() as usize);
    assert_eq!(serde_json::to_value(&*EMPTY_PERSONAL_FM_CATALOG).unwrap(), fixture["emptyCatalog"]);
    assert_eq!(
        serde_json::to_value(get_personal_fm_scene_entry(Some("NIGHT_EMO"), &DEFAULT_PERSONAL_FM_CATALOG)).unwrap(),
        fixture["sceneLookup"]["night"]
    );
    assert!(get_personal_fm_scene_entry(Some("missing"), &DEFAULT_PERSONAL_FM_CATALOG).is_none());
    assert!(get_personal_fm_scene_entry(None, &DEFAULT_PERSONAL_FM_CATALOG).is_none());
}

#[test]
fn personal_fm_selection_behavior_matches_upstream_fixture() {
    let fixture = fixture();
    let inputs = vec![
        Value::Null,
        Value::Null,
        json!(0),
        json!("SCENE_RCMD"),
        json!([]),
        json!({}),
        json!({"mode":"DEFAULT","scene":null}),
        json!({"mode":"SCENE_RCMD","scene":"NIGHT_EMO"}),
        json!({"mode":"SCENE_RCMD","scene":"missing"}),
        json!({"mode":"SCENE_RCMD","scene":null}),
        json!({"mode":"DEFAULT","scene":"NIGHT_EMO"}),
        json!({"mode":"missing","scene":"NIGHT_EMO"}),
        json!({"mode":3,"scene":4}),
    ];
    let normalized: Vec<Value> = inputs
        .iter()
        .map(|input| {
            serde_json::to_value(normalize_personal_fm_selection(input, &DEFAULT_PERSONAL_FM_CATALOG)).unwrap()
        })
        .collect();
    assert_eq!(normalized, fixture["normalized"].as_array().unwrap().clone());

    let custom = custom_catalog();
    let custom_inputs = [
        json!({"mode":PERSONAL_FM_MODES[0].id,"scene":PERSONAL_FM_SCENES[0].id}),
        json!({"mode":"SCENE_RCMD","scene":PERSONAL_FM_SCENES[0].id}),
        json!({"mode":"SCENE_RCMD","scene":PERSONAL_FM_SCENES[2].id}),
    ];
    let custom_normalized: Vec<Value> = custom_inputs
        .iter()
        .map(|input| serde_json::to_value(normalize_personal_fm_selection(input, &custom)).unwrap())
        .collect();
    assert_eq!(custom_normalized, fixture["normalizedCustom"].as_array().unwrap().clone());

    let equality = vec![
        is_same_personal_fm_selection(
            &PersonalFmSelection { mode: "DEFAULT".to_owned(), scene: None },
            &DEFAULT_PERSONAL_FM_SELECTION,
        ),
        is_same_personal_fm_selection(
            &PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("NIGHT_EMO".to_owned()) },
            &PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("NIGHT_EMO".to_owned()) },
        ),
        is_same_personal_fm_selection(
            &PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("NIGHT_EMO".to_owned()) },
            &PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("CURE".to_owned()) },
        ),
        is_default_personal_fm_selection(&DEFAULT_PERSONAL_FM_SELECTION),
        is_default_personal_fm_selection(&PersonalFmSelection {
            mode: "DEFAULT".to_owned(),
            scene: Some("NIGHT_EMO".to_owned()),
        }),
    ];
    assert_eq!(
        equality,
        fixture["equality"].as_array().unwrap().iter().map(|value| value.as_bool().unwrap()).collect::<Vec<_>>()
    );

    let scene_selection = PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("NIGHT_EMO".to_owned()) };
    let requests = vec![
        serde_json::to_value(to_personal_fm_request_options(&DEFAULT_PERSONAL_FM_SELECTION, None)).unwrap(),
        serde_json::to_value(to_personal_fm_request_options(&scene_selection, None)).unwrap(),
        serde_json::to_value(to_personal_fm_request_options(&scene_selection, Some(""))).unwrap(),
        serde_json::to_value(to_personal_fm_request_options(&scene_selection, Some("station-x"))).unwrap(),
    ];
    assert_eq!(requests, fixture["requests"].as_array().unwrap().clone());
}

#[test]
fn personal_fm_labels_match_upstream_fixture() {
    let fixture = fixture();
    let custom = custom_catalog();
    let scene_selection = PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some("NIGHT_EMO".to_owned()) };
    assert_eq!(
        personal_fm_entry_label(&PERSONAL_FM_SCENES[0].label_key, &PERSONAL_FM_SCENES[0].label_fallback, fake_t),
        fixture["labels"]["entry"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_selection_label(&DEFAULT_PERSONAL_FM_SELECTION, &DEFAULT_PERSONAL_FM_CATALOG, fake_t),
        fixture["labels"]["defaultSelection"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_selection_label(&scene_selection, &DEFAULT_PERSONAL_FM_CATALOG, fake_t),
        fixture["labels"]["sceneSelection"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_selection_label(
            &PersonalFmSelection { mode: "missing".to_owned(), scene: None },
            &DEFAULT_PERSONAL_FM_CATALOG,
            fake_t
        ),
        fixture["labels"]["missingMode"].as_str().unwrap()
    );

    assert_eq!(get_personal_fm_picker_title(None, i18n), fixture["i18n"]["pickerDefault"].as_str().unwrap());
    assert_eq!(get_personal_fm_picker_title(Some(&custom), i18n), fixture["i18n"]["pickerCustom"].as_str().unwrap());
    assert_eq!(get_personal_fm_open_picker_label(None, i18n), fixture["i18n"]["openDefault"].as_str().unwrap());
    assert_eq!(get_personal_fm_open_picker_label(Some(&custom), i18n), fixture["i18n"]["openCustom"].as_str().unwrap());
    assert_eq!(
        get_personal_fm_status_text(PersonalFmStatusKind::Applied, None, i18n),
        fixture["i18n"]["statusAppliedDefault"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_status_text(PersonalFmStatusKind::Applied, Some(&custom), i18n),
        fixture["i18n"]["statusAppliedCustom"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_status_text(PersonalFmStatusKind::Empty, Some(&custom), i18n),
        fixture["i18n"]["statusEmptyCustom"].as_str().unwrap()
    );
    assert_eq!(
        get_personal_fm_status_text(PersonalFmStatusKind::Failed, None, i18n),
        fixture["i18n"]["statusFailedNull"].as_str().unwrap()
    );
}
