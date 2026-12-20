use folia_ui_rune::execute_shortcuts::*;
use serde_json::Value;
fn command(id:&str,shortcut:&str)->ExecutePaletteCommand{ExecutePaletteCommand{id:id.into(),execute_shortcut:Some(shortcut.into()),scope:None,scope_owner:None}}
#[test]
fn execute_surface_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/execute-surface-fixture.json")).unwrap();
 let commands=vec![command("alpha","a"),command("play","pl"),command("pause","pa")];let index=build_execute_shortcut_index(&commands);
 for query in ["","p","pl","x"]{
  let resolution=resolve_execute_shortcut(&index,query);
  let qact=execute_surface_query_action(&resolution);let sact=execute_surface_submit_action(&resolution);let eact=execute_surface_escape_action(query);
  let qrow=f["rows"].as_array().unwrap().iter().find(|r|r["label"]==format!("query:{query}")).unwrap();
  let srow=f["rows"].as_array().unwrap().iter().find(|r|r["label"]==format!("submit:{query}")).unwrap();
  let erow=f["rows"].as_array().unwrap().iter().find(|r|r["label"]==format!("escape:{query}")).unwrap();
  match&qact{ExecuteSurfaceAction::Execute(id)=>assert_eq!(qrow["result"],format!("ran:{id}")),ExecuteSurfaceAction::Noop=>assert!(qrow["result"].is_null()),_=>panic!()}
  match&sact{ExecuteSurfaceAction::Execute(id)=>assert_eq!(srow["result"],format!("ran:{id}")),ExecuteSurfaceAction::Rejected=>assert_eq!(srow["result"],false),_=>panic!()}
  match&eact{ExecuteSurfaceAction::ClearAndConsume=>{assert_eq!(erow["result"],true);assert_eq!(erow["setTo"],"")},ExecuteSurfaceAction::PassThrough=>{assert_eq!(erow["result"],false);assert!(erow["setTo"].is_null())},_=>panic!()}
 }
}
