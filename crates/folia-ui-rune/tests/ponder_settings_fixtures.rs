use folia_ui_rune::{settings_panel,settings_region};
use serde_json::{Value,json};
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn ponder_settings_anchor_helpers_match_upstream_fixture(){let f:Value=serde_json::from_str(include_str!("fixtures/ponder-settings-fixture.json")).unwrap();assert_eq!(norm(&settings_panel("settings","label.key",0.2,0.8,0.4)),norm(&f["panel"]));assert_eq!(norm(&settings_region(&json!({"left":0.1,"top":0.2,"width":0.3,"height":0.4}),"region.key")),norm(&f["region"]));}
