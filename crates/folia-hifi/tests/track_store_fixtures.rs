use folia_hifi::HifiTrackStoreModel;
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn hifi_track_store_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-trackstore-fixture.json")).unwrap();let mut store=HifiTrackStoreModel::new();
 store.show_track(json!({"trackKey":"t1","songKey":"s1","origin":"local","localSourceKey":"l1"}),&json!({"loadState":"ready","sourceSpec":{"codec":"x"}}));assert_eq!(store.to_json(),row(&f,"show")["state"]);
 store.next=json!({"trackKey":"n"});store.load_error=json!("x");store.show_track(json!({"trackKey":"t2","songKey":"s2","origin":"local","localSourceKey":null}),&Value::Null);assert_eq!(store.to_json(),row(&f,"reshowClearsPatch")["state"]);
 store.clear_track(&json!({"loadState":"failed","loadError":"x"}));assert_eq!(store.to_json(),row(&f,"clear")["state"]);
 let a=store.next_attempt();let b=store.next_attempt();let want=row(&f,"attempts");assert_eq!(a,want["a"]);assert_eq!(b,want["b"]);assert_eq!(store.is_current_attempt(a),want["currentA"]);assert_eq!(store.is_current_attempt(b),want["currentB"]);
 let want=row(&f,"trackKeyChecks");assert_eq!(store.is_current_track_key(None),want["nullOut"]);assert_eq!(store.is_current_track_key(Some("t2")),want["missing"]);assert_eq!(store.is_current_track_key(Some("other")),want["wrong"]);
}
