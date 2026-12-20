use folia_ui_rune::{project_explore_headings,project_explore_items};
use serde_json::{Value,json};
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn bravais_explore_projection_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/bravais-explore-fixture.json")).unwrap();
 assert_eq!(norm(&json!(project_explore_items(f["tiles"].as_array().unwrap()))),norm(&f["items"]));
 assert_eq!(norm(&json!(project_explore_headings(f["sections"].as_array().unwrap(),&|key:&str|format!("T:{key}")))),norm(&f["headings"]));
}
