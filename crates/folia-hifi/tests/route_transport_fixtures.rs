use folia_hifi::HifiRouteTransportModel;
use serde_json::Value;
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn hifi_play_intent_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-intent-fixture.json")).unwrap();
 let mut model=HifiRouteTransportModel::default();let mut intent=true;
 let snap=|model:&HifiRouteTransportModel,intent:bool,label:&str|{let r=row(&f,label);assert_eq!(intent,r["ref"].as_bool().unwrap(),"{label}");assert_eq!(model.is_track_started("a"),r["startedA"].as_bool().unwrap(),"{label}");assert_eq!(model.is_track_started("b"),r["startedB"].as_bool().unwrap(),"{label}")};
 model.bind_play_intent();snap(&model,intent,"bound");
 model.spend_play_intent("a",&mut intent);snap(&model,intent,"spendA");
 model.spend_play_intent("a",&mut intent);snap(&model,intent,"spendAAgain");
 intent=true;model.spend_play_intent("b",&mut intent);snap(&model,intent,"spendB");
 intent=true;model.spend_adopted_play_intent("b",&mut intent);snap(&model,intent,"adoptB");
 model.unbind_play_intent();intent=true;snap(&model,intent,"unbound");
}
