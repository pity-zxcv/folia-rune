use folia_mods::{export_mode_mod_id,export_mode_problem,export_mode_wait_target};
use serde_json::Value;
#[test]
fn export_mode_problem_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/export-mode-fixture.json")).unwrap();
 for row in f.as_array().unwrap(){
  assert_eq!(export_mode_problem(row["mode"].as_str().unwrap(),false),row["problem"].as_str());
  assert_eq!(export_mode_problem(row["mode"].as_str().unwrap(),true),None);
 }
 assert_eq!(export_mode_mod_id("mod:abc:style"),"abc");assert_eq!(export_mode_mod_id("plain"),"");
}

#[test]
fn export_mode_wait_target_matches_upstream_start_gate(){
 assert_eq!(export_mode_wait_target("plain",false,true),None);
 assert_eq!(export_mode_wait_target("mod:abc:style",true,true),None);
 assert_eq!(export_mode_wait_target("mod:abc:style",false,false),None);
 assert_eq!(export_mode_wait_target("mod:abc:style",false,true).as_deref(),Some("abc"));
 assert_eq!(export_mode_wait_target("mod:",false,true).as_deref(),Some(""));
}
