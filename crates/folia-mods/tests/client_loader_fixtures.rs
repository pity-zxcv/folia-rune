use folia_mods::{FOLIUM_START_LIMIT_MS,folium_client_starts_in,folium_mod_name_fallback,is_folium_source_mod,plan_folium_client_reconcile};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn client_loader_placement_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/clientloader-fixture.json")).unwrap();
 assert_eq!(FOLIUM_START_LIMIT_MS,row(&f,"startLimit")["out"].as_u64().unwrap());
 for(label,mod_entry)in[("ordinary",json!({"kind":"mod"})),("source",json!({"kind":"source"})),("missing",json!({}))]{
  assert_eq!(is_folium_source_mod(&mod_entry),row(&f,&format!("source:{label}"))["out"].as_bool().unwrap(),"{label}");
 }
 for context in["main","export"]{for(label,mod_entry)in[
  ("ordinaryNoContexts",json!({"kind":"mod"})),("sourceNoContexts",json!({"kind":"source"})),("mainOnly",json!({"kind":"mod","contexts":["main"]})),("exportOnly",json!({"kind":"mod","contexts":["export"]})),("sourceBoth",json!({"kind":"source","contexts":["main","export"]})),("emptyContexts",json!({"kind":"mod","contexts":[]})),
 ]{
  let key=format!("starts:{context}:{label}");assert_eq!(folium_client_starts_in(&mod_entry,context),row(&f,&key)["out"].as_bool().unwrap(),"{key}");
 }}
 assert_eq!(folium_mod_name_fallback(&Default::default(),"never-started"),row(&f,"nameFallback")["out"].as_str().unwrap());
}


#[test]
fn client_reconcile_plan_matches_upstream_ordering(){
 let mods:Value=json!([
  {"id":"ordinary-z","kind":"mod","status":"loaded","clientUrl":"u-z","loadOrder":20},
  {"id":"source-b","kind":"source","status":"loaded","clientUrl":"u-sb","loadOrder":30},
  {"id":"ordinary-a","kind":"mod","status":"loaded","clientUrl":"u-a","loadOrder":20},
  {"id":"source-a","kind":"source","status":"loaded","clientUrl":"u-sa","loadOrder":10},
  {"id":"disabled","kind":"mod","status":"disabled","clientUrl":"u-off","loadOrder":1},
  {"id":"no-url","kind":"mod","status":"loaded","clientUrl":"","loadOrder":1},
  {"id":"wrong-context","kind":"mod","status":"loaded","clientUrl":"u-context","contexts":["export"],"loadOrder":1}
 ]);
 let active=json!([
  {"id":"keep","url":"u-keep"},
  {"id":"changed","url":"old-url"},
  {"id":"missing","url":"u-missing"}
 ]);
 let mut with_keep=mods.as_array().unwrap().clone();
 with_keep.insert(0,json!({"id":"keep","kind":"mod","status":"loaded","clientUrl":"u-keep","loadOrder":0}));
 with_keep.insert(0,json!({"id":"changed","kind":"mod","status":"loaded","clientUrl":"new-url","loadOrder":0}));
 let plan=plan_folium_client_reconcile(&with_keep,active.as_array().unwrap(),"main");
 assert_eq!(plan.teardowns,vec!["changed","missing"]);
 assert_eq!(plan.source_group,vec!["source-a","source-b"]);
 assert_eq!(plan.ordinary,vec!["changed","ordinary-a","ordinary-z"]);

 let export=plan_folium_client_reconcile(&with_keep,&[],"export");
 assert!(export.source_group.is_empty());
 assert!(export.ordinary.iter().all(|id|!id.starts_with("source-")));

 // Upstream Map construction keeps the first key position but the last duplicate value.
 let duplicate=json!([
  {"id":"dup","kind":"mod","status":"loaded","clientUrl":"first","loadOrder":1},
  {"id":"other","kind":"mod","status":"loaded","clientUrl":"other","loadOrder":2},
  {"id":"dup","kind":"mod","status":"loaded","clientUrl":"last","loadOrder":0}
 ]);
 let duplicate_plan=plan_folium_client_reconcile(duplicate.as_array().unwrap(),&[],"main");
 assert_eq!(duplicate_plan.ordinary,vec!["dup","other"]);
 let active_duplicate=json!([{"id":"dup","url":"first"}]);
 assert_eq!(plan_folium_client_reconcile(duplicate.as_array().unwrap(),active_duplicate.as_array().unwrap(),"main").teardowns,vec!["dup"]);
}
