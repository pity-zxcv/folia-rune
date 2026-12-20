use folia_mods::{SourceSwitchTable, switch_source_state_with};
use serde_json::{Value,json};
use std::collections::BTreeMap;

fn table(entries:&[(&str,&str)])->SourceSwitchTable{SourceSwitchTable{states:entries.iter().map(|(k,v)|(k.to_string(),v.to_string())).collect::<BTreeMap<_,_>>(),generation:0}}
fn states(value:&Value)->BTreeMap<String,String>{value.as_object().unwrap().iter().map(|(k,v)|(k.clone(),v.as_str().unwrap().into())).collect()}
#[test]
fn source_switches_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/source-switch-fixture.json")).unwrap();
 let mut stops=Vec::new();let mut calls=Vec::new();
 let mut t=table(&[]);
 let out=switch_source_state_with(&mut t,"sw","matching",true,|id|stops.push(id.to_string()),|id,state|{calls.push((id.to_string(),state.to_string()));Ok(json!({"ok":true,"states":{"sw":"matching"},"sourcesOnboarding":false}))}).unwrap();
 assert_eq!(out.answer,fixture["matchingAllowed"]["value"]);
 assert_eq!(out.stopped,true);assert_eq!(out.marked_disabled,false);assert_eq!(out.rolled_back,false);
 assert_eq!(json!(out.table.states),fixture["matchingAllowed"]["states"]);
 assert_eq!(stops,vec!["sw"]);assert_eq!(calls,vec![("sw".into(),"matching".into())]);
 stops.clear();calls.clear();
 let before=t.clone();
 let out=switch_source_state_with(&mut t,"unknown","matching",false,|id|stops.push(id.to_string()),|id,state|{calls.push((id.to_string(),state.to_string()));Ok(json!({"ok":true,"states":{},"sourcesOnboarding":false}))}).unwrap();
 assert_eq!(out.answer,fixture["matchingRejected"]["value"]);
 assert_eq!(out.table,before);assert!(stops.is_empty());assert!(calls.is_empty());
 let mut t=table(&[("sw","enabled")]);
 let out=switch_source_state_with(&mut t,"sw","disabled",true,|id|stops.push(id.to_string()),|id,state|{calls.push((id.to_string(),state.to_string()));Ok(json!({"ok":true,"states":{"sw":"disabled"},"sourcesOnboarding":false}))}).unwrap();
 assert_eq!(out.answer,fixture["disabledSuccess"]["value"]);
 assert!(out.stopped&&out.marked_disabled&&!out.rolled_back);
 assert_eq!(json!(out.table.states),fixture["disabledSuccess"]["states"]);
 assert_eq!(json!(fixture["disabledBeforeAnswer"]["states"]),json!({"sw":"disabled"}));
 let mut t=table(&[("sw","enabled"),("other","matching")]);
 let out=switch_source_state_with(&mut t,"sw","disabled",true,|_|{},|_,_|Ok(json!({"ok":false,"error":"no"}))).unwrap();
 assert_eq!(out.answer,fixture["disabledRefused"]["value"]);
 assert!(out.rolled_back);
 assert_eq!(json!(out.table.states),fixture["disabledRefused"]["states"]);
 let mut t=table(&[("sw","enabled")]);
 let error=switch_source_state_with(&mut t,"sw","disabled",true,|_|{},|_,_|Err(json!({"name":"Error","message":"ipc bad"}))).unwrap_err();
 assert_eq!(error,fixture["disabledThrow"]["error"]);
 assert_eq!(json!(t.states),fixture["disabledThrow"]["states"]);
 let mut t=table(&[("sw","disabled")]);
 let out=switch_source_state_with(&mut t,"sw","enabled",true,|id|stops.push(id.to_string()),|id,state|{calls.push((id.to_string(),state.to_string()));Ok(json!({"ok":true,"states":{"sw":"enabled"},"sourcesOnboarding":false}))}).unwrap();
 assert_eq!(out.answer,fixture["enabled"]["value"]);
 assert!(!out.stopped);
 assert_eq!(json!(out.table.states),fixture["enabled"]["states"]);
}
