use folia_hifi::HifiRouteGuard;
use serde_json::Value;
#[test]
fn hifi_route_guard_transitions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-transition-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let label=row["label"].as_str().unwrap();let before=&row["before"];let next=&row["next"];let mut guard=HifiRouteGuard::default();
  let engine=before.get("engineKey").and_then(Value::as_str);
  if let Some(orphan)=before.get("orphan").and_then(Value::as_str).or((label=="webSourceReleasesOrphan").then_some("orphan")){guard.note_unclaimed_hifi_track(true,Some(orphan),None,before["route"].as_str().unwrap(),before.get("audioSrc").and_then(Value::as_str),engine);}
  let current=!before.get("current").is_none_or(Value::is_null);
  let (_returned,effects)=guard.playback_transition(row["own"].as_bool().unwrap(),before["route"].as_str().unwrap(),before.get("audioSrc").and_then(Value::as_str),next["route"].as_str().unwrap(),next.get("audioSrc").and_then(Value::as_str),next.get("context").and_then(Value::as_str).unwrap_or("main"),current,engine);
  assert_eq!(effects.stop_engine,row["effects"]["stop"].as_i64().unwrap()>0,"{label} stop");
  assert_eq!(effects.clear_responder,row["effects"]["clear"].as_i64().unwrap()>0,"{label} clear");
  assert_eq!(effects.clear_track,row["effects"]["stop"].as_i64().unwrap()>0&&row["effects"]["clear"].as_i64().unwrap()>0,"{label} clear track");
  assert_eq!(effects.set_route_web,matches!(label,"hifiWebSource"|"hifiStage"),"{label} route");
 }
}
