use folia_omni::{
    BeginSaveOutcome, RecommendationPreferencesStore, SaveResolution, current_preferences_owner,
    select_preferences_account_key,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/preference-store-fixture.json")).expect("fixture")
}

fn prefs(value: &str) -> Value {
    json!({"items":[
        {"key":"mood","kind":"choice","value":value,"defaultValue":"a","options":[{"value":"a"},{"value":"b"}]},
        {"key":"familiar","kind":"ratio","value":50,"defaultValue":50,"min":0,"max":100,"snapWithin":3}
    ]})
}

fn snap(store: &RecommendationPreferencesStore, reads: usize, saves: &[Value]) -> Value {
    let mut state = serde_json::to_value(&store.state).unwrap();
    state.as_object_mut().unwrap().insert("reads".to_owned(), json!(vec!["read"; reads]));
    state.as_object_mut().unwrap().insert("saves".to_owned(), json!(saves));
    state
}

fn begin_save(
    store: &mut RecommendationPreferencesStore,
    intent: Option<&str>,
    owner: &str,
) -> (String, Option<folia_omni::SaveStart>) {
    match store.begin_save(intent, Some(owner)) {
        BeginSaveOutcome::Immediate(outcome) => (outcome.to_owned(), None),
        BeginSaveOutcome::Started(start) => ("started".to_owned(), Some(start)),
    }
}

fn save_changes(value: &str, number: Option<i64>) -> Value {
    if let Some(number) = number { json!({"familiar":number}) } else { json!({"mood":value}) }
}

#[test]
fn recommendation_preferences_store_matches_upstream_fixture() {
    let fixture = fixture();
    let mut store = RecommendationPreferencesStore::new();
    let mut saves: Vec<Value> = Vec::new();

    assert_eq!(current_preferences_owner("netease", Some("authenticated"), Some("u1"), false), None);
    assert_eq!(fixture[0][1], Value::Null);
    let (_ticket, owner, pending) = store.begin_open(None);
    assert!(owner.is_none() && !pending);
    assert_eq!(snap(&store, 0, &[]), fixture[1][1]);

    let mut store = RecommendationPreferencesStore::new();
    let owner = current_preferences_owner("netease", Some("authenticated"), Some("u1"), true).unwrap();
    assert_eq!(owner, fixture[2][1].as_str().unwrap());
    assert_eq!(
        select_preferences_account_key("netease", Some("authenticated"), Some("u1")),
        fixture[3][1].as_str().unwrap()
    );
    let (ticket, owner_value, pending) = store.begin_open(Some(owner.clone()));
    assert!(!pending);
    assert!(store.resolve_open_success(ticket, owner_value.as_deref().unwrap(), Some(&owner), prefs("a")));
    assert_eq!(snap(&store, 1, &[]), fixture[4][1]);

    let (outcome, start) = begin_save(&mut store, None, &owner);
    assert!(start.is_none());
    assert_eq!(json!({"outcome":outcome,"state":snap(&store,1,&[])}), fixture[5][1]);

    store.set_value("missing", json!("x"));
    store.set_value("mood", json!("b"));
    assert_eq!(snap(&store, 1, &[]), fixture[6][1]);

    let (_started, start) = begin_save(&mut store, None, &owner);
    let start = start.unwrap();
    saves.push(start.changes.clone());
    assert_eq!(start.changes, save_changes("b", None));
    let outcome = store.resolve_save(start, SaveResolution::Saved { confirmed: true }, Some(&owner));
    assert_eq!(json!({"outcome":outcome,"state":snap(&store,1,&saves)}), fixture[7][1]);

    store.set_value("familiar", json!(60));
    let (_started, start) = begin_save(&mut store, None, &owner);
    let start = start.unwrap();
    saves.push(start.changes.clone());
    assert_eq!(start.changes, save_changes("", Some(60)));
    let outcome = store.resolve_save(start, SaveResolution::Saved { confirmed: false }, Some(&owner));
    assert_eq!(json!({"outcome":outcome,"state":snap(&store,1,&saves)}), fixture[8][1]);

    let (_started, start) = begin_save(&mut store, Some("reset"), &owner);
    let start = start.unwrap();
    saves.push(start.changes.clone());
    assert_eq!(start.changes, json!({"mood":"a"}));
    let outcome = store.resolve_save(start, SaveResolution::Saved { confirmed: true }, Some(&owner));
    assert_eq!(json!({"outcome":outcome,"state":snap(&store,1,&saves)}), fixture[9][1]);

    let mut store = RecommendationPreferencesStore::new();
    let mut saves: Vec<Value> = Vec::new();
    let owner = current_preferences_owner("netease", Some("authenticated"), Some("u1"), true).unwrap();
    let (ticket, owner_value, _) = store.begin_open(Some(owner.clone()));
    assert!(store.resolve_open_success(ticket, owner_value.as_deref().unwrap(), Some(&owner), prefs("a")));
    store.set_value("mood", json!("b"));
    let (_started, start) = begin_save(&mut store, None, &owner);
    let start = start.unwrap();
    saves.push(start.changes.clone());
    let outcome = store.resolve_save(start, SaveResolution::Saved { confirmed: true }, Some("netease:u2"));
    assert_eq!(json!({"outcome":outcome,"state":snap(&store,1,&saves)}), fixture[10][1]);
}
