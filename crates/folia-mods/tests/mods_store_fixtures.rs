use folia_mods::{MAX_MOD_LOG_ENTRIES,append_mod_log_entry,mod_market_readme_should_load,mod_market_take_requested_query,mod_settings_row_id,mods_list_after_toggle,mods_selected_after_refresh};
use serde_json::{Value,json};
#[test]
fn mods_store_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/mod-store-fixture.json")).unwrap();
 assert_eq!(mod_settings_row_id("abc"),f["rowId"].as_str().unwrap());
 let mut logs=Vec::new();
 for index in 0..52{append_mod_log_entry(&mut logs,json!({"index":index}))}
 assert_eq!(logs.len(),MAX_MOD_LOG_ENTRIES);
 assert_eq!(logs.iter().map(|entry|entry["index"].as_u64().unwrap()).collect::<Vec<_>>(),f["logs"].as_array().unwrap().iter().map(Value::as_u64).collect::<Option<Vec<_>>>().unwrap());
 assert_eq!(mods_selected_after_refresh(Some("keep"),&["keep","other"]),Some("keep"));
 assert_eq!(mods_selected_after_refresh(Some("gone"),&["other"]),None);
 let current=vec![json!({"id":"m"})];
 for row in f["toggle"].as_array().unwrap(){
  let label=row["label"].as_str().unwrap();
  let (ok,answer)=match label{
   "okEmpty"=>(true,Vec::new()),
   "failedNonempty"=>(false,vec![json!({"id":"replacement"})]),
   _=>(false,Vec::new()),
  };
  let out=mods_list_after_toggle(&current,ok,&answer);
  assert_eq!(out.iter().map(|entry|entry["id"].as_str().unwrap()).collect::<Vec<_>>(),row["mods"].as_array().unwrap().iter().map(|id|id.as_str().unwrap()).collect::<Vec<_>>(), "{label}");
 }
 assert!(!mod_market_readme_should_load(Some((Some("hello"),None))));
 assert!(mod_market_readme_should_load(Some((None,Some("bad")))));
 assert!(!mod_market_readme_should_load(Some((None,None))));
 assert!(mod_market_readme_should_load(None));
 let mut query=Some("needle".to_string());
 assert_eq!(mod_market_take_requested_query(&mut query),Some("needle".into()));
 assert_eq!(mod_market_take_requested_query(&mut query),None);
}
