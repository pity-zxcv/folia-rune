use folia_omni::{build_system_findings,is_system_device_unknown,lists_own_stream,OWN_STREAM_MARK,SYSTEM_DEVICE_UNKNOWN};
use serde_json::Value;
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
#[test]
fn hifi_pipewire_system_findings_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-system-fixture.json")).unwrap();
 assert_eq!(SYSTEM_DEVICE_UNKNOWN,f["constants"]["SYSTEM_DEVICE_UNKNOWN"].as_str().unwrap());assert_eq!(OWN_STREAM_MARK,f["constants"]["OWN_STREAM_MARK"].as_str().unwrap());
 for row in f["cases"].as_array().unwrap(){let got=build_system_findings(&row["out"],&row["probe"]);assert_eq!(norm(&got),norm(&row["result"]),"{:?} got {got}",row["label"])}
 let unknown=f["cases"].as_array().unwrap().last().unwrap()["result"]["report"].clone();
 assert_eq!(is_system_device_unknown(&unknown),f["meta"]["isUnknown"].as_bool().unwrap());assert_eq!(is_system_device_unknown(&Value::Null),f["meta"]["isUnknownNull"].as_bool().unwrap());
 for((input,want))in [Some("x (Folia), other"),Some("other"),None].iter().zip(f["meta"]["listsOwn"].as_array().unwrap()){assert_eq!(lists_own_stream(*input),want.as_bool().unwrap())}
}
