use folia_omni::build_signal_path;
use serde_json::Value;
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
#[test]
fn hifi_signal_path_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/signal-path-fixture.json")).unwrap();
 for row in f["cases"].as_array().unwrap(){
  let got=build_signal_path(&row["spec"],&row["state"],&row["settings"],&row["probe"]);
  assert_eq!(norm(&got),norm(&row["out"]),"{}",row["label"]);
 }
}
