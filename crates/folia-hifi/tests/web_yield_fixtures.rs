use folia_hifi::{find_playback_deck_ids,resume_web_engine_plan,yield_web_engine_plan};
use serde_json::Value;
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn web_engine_yield_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-yield-fixture.json")).unwrap();
 for(label,state)in [("yield-running",Some("running")),("yield-suspended",Some("suspended")),("yield-null",None)]{
  let got=yield_web_engine_plan(&["a".into(),"b".into()],state);assert_eq!(got,row(&f,label)["events"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>(),"{label}");
 }
 for state in ["running","suspended","closed"]{let label=format!("resume-{state}");assert_eq!(resume_web_engine_plan(Some(state)),row(&f,&label)["events"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>(),"{label}")}
 for label in ["findBoth","findActiveDuplicate"]{
  let active=(label=="findActiveDuplicate").then_some("a");
  assert_eq!(find_playback_deck_ids(&["a".into(),"b".into()],active),row(&f,label)["ids"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>(),"{label}");
 }
}
