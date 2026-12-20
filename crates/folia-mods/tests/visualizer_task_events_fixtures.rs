use folia_mods::{FoliumVisualizerTaskEvents,folium_tuning_event_key};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn visualizer_task_event_batching_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/visualizer-taskevents-fixture.json")).unwrap();let key=folium_tuning_event_key("sonnet");let mut batch=FoliumVisualizerTaskEvents::default();batch.prime(&key,json!({"mgDensity":1}).to_string());let user=json!({"kind":"user","modId":null});
 batch.note_change(&key,user.clone());batch.note_change(&key,user.clone());assert!(batch.flush_queued());let mut visible=json!({"mgDensity":0.8});let out=batch.flush(|k|if k==key{Some(visible.to_string())}else{None});
 assert_eq!(out.len(),1);assert_eq!(out[0].key,key);assert_eq!(out[0].origin,user);
 let expected=&row(&f,"twoUserWritesOneTask")["events"];assert_eq!(expected.as_array().unwrap().len(),1);assert_eq!(expected[0]["mgDensity"],json!(0.8));assert_eq!(expected[0]["origin"],json!({"kind":"user","modId":null}));
 // The store object changed for a key mods cannot see, but the visible tuning signature did not: no event.
 visible=json!({"mgDensity":0.8});batch.note_change(&key,json!({"kind":"user","modId":null}));assert!(batch.flush(|k|if k==key{Some(visible.to_string())}else{None}).is_empty());assert!(row(&f,"modInvisibleKeyOnly")["events"].as_array().unwrap().is_empty());
}
