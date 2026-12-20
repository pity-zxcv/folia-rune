use folia_omni::apply_initial_source_states_read;
use folia_omni::{SourceState,SourceStates};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn assert_row(f:&Value,label:&str,bridge:bool,response:Option<&Value>){
 let expected=row(f,label);let mut states=SourceStates::default();let answer=apply_initial_source_states_read(&mut states,bridge,response);
 assert_eq!(answer,expected["answer"].as_bool().unwrap(),"{label}");assert_eq!(states.onboarding_owed(),expected["owed"].as_bool().unwrap(),"{label}");
 let qq=match expected["qq"].as_str().unwrap(){"enabled"=>SourceState::Enabled,"matching"=>SourceState::Matching,"disabled"=>SourceState::Disabled,_=>unreachable!()};assert_eq!(states.get("qq"),qq,"{label}");
}
#[test]
fn source_states_sync_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/sourcestates-sync-fixture.json")).unwrap();
 assert_row(&f,"noBridge",false,None);
 assert_row(&f,"readSuccess",true,Some(&json!({"ok":true,"states":{"qq":"disabled"},"sources":[],"sourcesOnboarding":false,"hasSourceMods":true})));
 assert_row(&f,"readRefused",true,Some(&json!({"ok":false,"error":"not-ready"})));
 assert_row(&f,"readThrows",true,None);
}
