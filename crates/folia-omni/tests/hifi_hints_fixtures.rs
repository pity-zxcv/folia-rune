use folia_omni::{pipewire_allowed_rates_snippet,system_rate_hints,PIPEWIRE_UNFORCE_RATE_COMMAND};
use serde_json::{Value,json};
fn tr(key:&str,params:Value)->String{format!("{}|{}",key,serde_json::to_string(&params).unwrap())}
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
#[test]
fn hifi_system_hints_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-hints-fixture.json")).unwrap();
 assert_eq!(PIPEWIRE_UNFORCE_RATE_COMMAND,f["command"].as_str().unwrap());
 for((input,want))in [None,Some(768000.0),Some(44100.0),None].iter().zip(f["snippets"].as_array().unwrap()){assert_eq!(pipewire_allowed_rates_snippet(*input),want.as_str().unwrap())}
 for row in f["cases"].as_array().unwrap(){let got=system_rate_hints(&row["path"],&tr);assert_eq!(norm(&json!(got)),norm(&row["out"]),"{:?}",row["label"])}
}
