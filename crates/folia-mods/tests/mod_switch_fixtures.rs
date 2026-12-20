use folia_mods::switch_mod_on_with;
use serde_json::{Value,json};
use std::cell::RefCell;
fn run(mod_info:Value,on:bool,toggle_answers:Vec<Value>,source_answers:Vec<Value>)->(Value,Vec<String>){
 let events=RefCell::new(Vec::new());let toggle_answers=RefCell::new(toggle_answers);let source_answers=RefCell::new(source_answers);
 let answer=switch_mod_on_with(&mod_info,on,
  |id,enabled|{events.borrow_mut().push(format!("toggle:{}:{}",id,enabled));if toggle_answers.borrow_mut().is_empty(){json!({"ok":true})}else{toggle_answers.borrow_mut().remove(0)}},
  |id,state|{events.borrow_mut().push(format!("source:{}:{}",id,state));if source_answers.borrow_mut().is_empty(){json!({"ok":true})}else{source_answers.borrow_mut().remove(0)}},
  ||events.borrow_mut().push("refresh".into()));
 (answer,events.into_inner())
}
#[test]
fn mod_switch_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/mod-switch-fixture.json")).unwrap();
 let cases=vec![
 ("plain",json!({"id":"m","enabled":false,"sources":[]}),true,vec![],vec![]),
 ("enableNeedsMod",json!({"id":"m","enabled":false,"sourcesOff":true,"sources":[{"id":"s1","state":"disabled"},{"id":"s2","state":"disabled"}]}),true,vec![],vec![]),
 ("enableAlreadyOn",json!({"id":"m","enabled":true,"sourcesOff":false,"sources":[{"id":"s1","state":"enabled"}]}),true,vec![],vec![]),
 ("enableModFails",json!({"id":"m","enabled":false,"sourcesOff":true,"sources":[{"id":"s1","state":"disabled"}]}),true,vec![json!({"ok":false,"error":"no"})],vec![]),
 ("disableMixed",json!({"id":"m","enabled":true,"sources":[{"id":"s1","state":"enabled"},{"id":"s2","state":"disabled"},{"id":"s3","state":"matching"}]}),false,vec![],vec![]),
 ("disableFailure",json!({"id":"m","enabled":true,"sources":[{"id":"s1","state":"enabled"},{"id":"s2","state":"enabled"}]}),false,vec![],vec![json!({"ok":false,"error":"bad"}),json!({"ok":true})]),
 ];
 for (key,mod_info,on,toggles,sources) in cases{
  let (answer,events)=run(mod_info,on,toggles,sources);
  assert_eq!(answer,fixture[key]["answer"],"{}",key);
  assert_eq!(json!(events),fixture[key]["events"],"{}",key);
 }
}
