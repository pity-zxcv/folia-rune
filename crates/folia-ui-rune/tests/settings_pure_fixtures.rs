use folia_ui_rune::{build_settings_nav_groups,find_settings_nav_item,flatten_settings_nav_items,kit_motion_tokens,kit_transition,settings_nav_group_specs,KIT_CONFIRM,KIT_FAST,KIT_FLASH,KIT_MOVE,KIT_SHOW,KIT_TOOLTIP_DELAY,KIT_UNFOLD};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
fn eq(a:&Value,b:&Value)->bool{norm(a)==norm(b)}
#[test]
fn settings_pure_helpers_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/settings-pure-fixture.json")).unwrap();
 for(k,v)in[("fast",KIT_FAST),("move",KIT_MOVE),("unfold",KIT_UNFOLD),("show",KIT_SHOW),("flash",KIT_FLASH),("tooltipDelay",KIT_TOOLTIP_DELAY),("confirm",KIT_CONFIRM)]{assert_eq!(v,f["kitMotion"][k].as_f64().unwrap())}
 for row in f["tokens"].as_array().unwrap(){assert!(eq(&kit_motion_tokens(row["reduced"].as_bool().unwrap()),&row["out"]))}
 for row in f["transitions"].as_array().unwrap(){assert!(eq(&kit_transition(row["duration"].as_str().unwrap(),row["reduced"].as_bool().unwrap()),&row["out"]))}
 assert!(eq(&settings_nav_group_specs(),&f["navSpecs"]));
 let t=|key:&str|key.to_string();
 for row in f["nav"].as_array().unwrap(){
  let groups=build_settings_nav_groups(row["isElectron"].as_bool().unwrap(),t);
  assert!(eq(&json!(groups),&row["groups"]));
  assert!(eq(&json!(flatten_settings_nav_items(&groups)),&row["flat"]));
  let lyrics=find_settings_nav_item(&groups,"lyrics");assert_eq!(lyrics.get("label").cloned().unwrap_or(Value::Null),row["foundLyrics"]);
  let mods=find_settings_nav_item(&groups,"mods");assert_eq!(mods.get("label").cloned().unwrap_or(Value::Null),row["foundMods"]);
 }
}
