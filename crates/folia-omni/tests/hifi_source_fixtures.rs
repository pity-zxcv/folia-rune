use folia_omni::navidrome_source_spec;
use serde_json::Value;
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
#[test]
fn navidrome_hifi_source_spec_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-source-fixture.json")).unwrap();
 for row in f.as_array().unwrap(){assert_eq!(norm(&navidrome_source_spec(&row["input"])),norm(&row["out"]),"{row}")}
}
