use folia_ui_rune::settings_page_options::settings_page_options_catalog;
use serde_json::Value;
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn settings_page_option_catalog_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/settings-pages-fixture.json")).unwrap();
 assert_eq!(norm(&settings_page_options_catalog()),norm(&fixture));
}
