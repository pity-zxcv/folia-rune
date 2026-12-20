use folia_omni::{lyric_fallback_gate_limits,counts_as_source_failure,lyric_fallback_failure_of};
use serde_json::{Value,json};
fn err(row:&str)->Value{match row{
 "kindRate"=>json!({"kind":"rate-limited"}),"kindNetwork"=>json!({"kind":"network"}),"kindTimeout"=>json!({"kind":"timeout"}),"kindOther"=>json!({"kind":"x"}),
 "status429"=>json!({"status":429}),"httpStatus403"=>json!({"httpStatus":403}),"status500"=>json!({"status":500}),
 "typeError"=>json!({"_typeError":true,"name":"TypeError"}),"timeoutName"=>json!({"name":"TimeoutError"}),"abortName"=>json!({"name":"AbortError"}),"plain"=>json!({"name":"Error"}),
 "gatePaused"=>json!({"_gateError":true,"reason":"paused"}),
 "providerNetwork"=>json!({"_providerError":true,"code":"network"}),"providerInvalid"=>json!({"_providerError":true,"code":"invalid-response"}),
 "provider429"=>json!({"_providerError":true,"code":"http","httpStatus":429}),"providerRetry"=>json!({"_providerError":true,"code":"http","httpStatus":500,"retryAfterMs":1000}),
 "providerOther"=>json!({"_providerError":true,"code":"unknown"}),_=>json!({})}}
#[test]
fn lyric_fallback_gate_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/lyric-fallback-gate-small-fixture.json")).unwrap();
 assert_eq!(lyric_fallback_gate_limits(),f["limits"]);
 for row in f["rows"].as_array().unwrap(){let e=err(row["label"].as_str().unwrap());assert_eq!(lyric_fallback_failure_of(&e),row["failure"].as_str().unwrap(),"{}",row["label"]);assert_eq!(counts_as_source_failure(&e),row["source"].as_bool().unwrap(),"{}",row["label"])}
 assert_eq!(f["cache"]["entries"]["search"]["max"],200);assert_eq!(f["cache"]["entries"]["chorus"]["ttlMs"],"Infinity");
}
