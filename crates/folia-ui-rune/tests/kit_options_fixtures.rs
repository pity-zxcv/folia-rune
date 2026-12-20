use folia_ui_rune::{is_drawn_here,settings_option};
use serde_json::{Value,json};
#[test]
fn settings_kit_options_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/kit-options-fixture.json")).unwrap();
 for(index,row)in f["rows"].as_array().unwrap().iter().enumerate(){
  let available=match index{4=>Some(false),5=>Some(true),_=>None};
  assert_eq!(is_drawn_here(row["input"].get("electronOnly").and_then(Value::as_bool).unwrap_or(false),available,row["electron"].as_bool().unwrap()),row["out"].as_bool().unwrap())
 }
 let group=json!({"id":"g","titleKey":"gt"});
 let plain=settings_option(&group,"row","label",None,None);
 assert_eq!(plain["id"],f["plain"]["id"]);assert_eq!(plain["labelKey"],f["plain"]["labelKey"]);assert_eq!(plain["group"],f["plain"]["group"]);assert!(plain.get("available").is_none());
 let marked=settings_option(&group,"row2","label2",Some(true),None);
 assert_eq!(marked["electronOnly"],f["marked"]["electronOnly"]);
}
