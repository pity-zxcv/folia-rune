use folia_omni::{can_offer_hifi_runtime_download,hifi_runtime_line,is_hifi_runtime_installing};
use serde_json::{Value,json};
fn tr(key:&str,params:Value)->String{format!("{}|{}",key,serde_json::to_string(&params).unwrap())}
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn hifi_runtime_state_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-runtime-fixture.json")).unwrap();
 for row in f["cases"].as_array().unwrap(){assert_eq!(norm(&hifi_runtime_line(&row["runtime"],&tr)),norm(&row["line"]),"{:?}",row["label"])}
 for row in f["matrix"].as_array().unwrap(){
  assert_eq!(is_hifi_runtime_installing(&row["runtime"],&row["progress"]),row["installing"].as_bool().unwrap(),"{} install",row["label"]);
  assert_eq!(can_offer_hifi_runtime_download(&row["runtime"],&row["progress"],row["platform"].as_str()),row["offer"].as_bool().unwrap(),"{} offer",row["label"]);
 }
}
