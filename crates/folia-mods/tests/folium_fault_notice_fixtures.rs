use folia_mods::{FoliumFaultNoticeAction,FoliumFaultNoticeModel};
use serde_json::Value;
fn step<'a>(f:&'a Value,label:&str)->&'a Value{f["steps"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn assert_step(f:&Value,label:&str,current:u64,model:&FoliumFaultNoticeModel){
 let expected=step(f,label);let owner:Option<String>=match current{0=>None,100=>Some("external:playing".to_owned()),101=>Some("external:saved".to_owned()),_=>model.shown_mod().map(|m|format!("notice:{m}"))};
 assert_eq!(owner.as_deref(),expected["owner"].as_str(),"{label}");
 if expected["type"].is_null(){assert_eq!(current,0,"{label}")}
}
#[test]
fn folium_fault_notice_queue_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-faultnotice-fixture.json")).unwrap();let mut model=FoliumFaultNoticeModel::new();let mut current=100u64;
 model.enqueue("fault-wait",Some("stage-layer"));model.enqueue("fault-wait-second",None);assert!(model.pump(current,0).is_empty());assert_step(&f,"external-blocks",current,&model);
 current=0;let actions=model.pump(current,0);let show=actions.iter().find_map(|a|match a{FoliumFaultNoticeAction::Show{token,toast_type,..}=>Some((*token,*toast_type)),_=>None}).unwrap();assert_eq!(show.1,"error");current=show.0;assert_step(&f,"first-after-external",current,&model);
 current=101;assert!(model.pump(current,2000).is_empty());assert_step(&f,"pushed-aside",current,&model);
 current=0;let actions=model.pump(current,2000);let show=actions.iter().find_map(|a|match a{FoliumFaultNoticeAction::Show{token,toast_type,..}=>Some((*token,*toast_type)),_=>None}).unwrap();assert_eq!(show.1,"error");current=show.0;assert_step(&f,"first-restored",current,&model);
 current=0;let actions=model.pump(current,14000);let show=actions.iter().find_map(|a|match a{FoliumFaultNoticeAction::Show{token,toast_type,..}=>Some((*token,*toast_type)),_=>None}).unwrap();assert_eq!(show.1,"error");current=show.0;assert_step(&f,"second-after-first-expired",current,&model);
 current=0;assert!(model.pump(current,26000).is_empty());assert_step(&f,"empty-at-end",current,&model);
}
