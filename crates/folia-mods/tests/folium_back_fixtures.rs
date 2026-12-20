use folia_mods::{FoliumBackStep,folium_back_step_name,step_folium_host_back};
use serde_json::Value;
#[test]
fn folium_host_back_page_ladder_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-back-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let input=&row["input"];let view=input.get("view").and_then(Value::as_str).unwrap_or("home");let panel=input.get("panel").and_then(Value::as_bool).unwrap_or(false);let home=input.get("homeTab").and_then(Value::as_str).is_some();let collection=input.get("collection").and_then(Value::as_bool).unwrap_or(false);let search=input.get("search").and_then(Value::as_bool).unwrap_or(false);
  let (taken,step)=step_folium_host_back(view,panel,home,collection,search,false,false);
  assert_eq!(taken,row["result"].as_bool().unwrap(),"{}",row["label"]);
  let calls=row["calls"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>();
  match step{
   FoliumBackStep::ClosePanel=>assert!(calls.is_empty(),"{}",row["label"]),
   FoliumBackStep::BackFromPlayer=>assert_eq!(calls,vec!["player"],"{}",row["label"]),
   FoliumBackStep::BackFromWall=>assert_eq!(calls,vec!["wall"],"{}",row["label"]),
   FoliumBackStep::CloseHomeTab=>assert!(calls.is_empty(),"{}",row["label"]),
   FoliumBackStep::BackCollection=>assert_eq!(calls,vec!["collection"],"{}",row["label"]),
   FoliumBackStep::CloseSearch=>assert_eq!(calls,vec!["search"],"{}",row["label"]),
   FoliumBackStep::NotTaken=>assert!(calls.is_empty(),"{}",row["label"]),
   FoliumBackStep::Ignored=>panic!("unexpected"),
  }
  assert!(folium_back_step_name(&step).len()>0);
 }
}
