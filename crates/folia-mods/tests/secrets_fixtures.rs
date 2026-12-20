use folia_mods::{FOLIUM_SECRET_MAX_BYTES, SecretDeclarations, SecretSubscriptions, secret_call_error, secrets_unavailable};
use serde_json::{Value,json};

#[test]
fn secrets_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/secrets-fixture.json")).unwrap();
 assert_eq!(FOLIUM_SECRET_MAX_BYTES as u64,fixture["maxBytes"].as_u64().unwrap());
 assert_eq!(secret_call_error(Some("no-electron-bridge")),fixture["noBridge"]["error"]);
 let mut declarations=SecretDeclarations::default();
 assert_eq!(declarations.declare("sec",&[]),None);
 assert!(!declarations.call_waits("sec"));
 assert_eq!(declarations.declare("sec",&["a".into(),"b".into()]),Some(("sec".into(),vec!["a".into(),"b".into()])));
 assert!(declarations.call_waits("sec"));
 declarations.settle_declaration("sec");
 assert!(!declarations.call_waits("sec"));
 assert_eq!(json!(["sec","declare",["a","b"],null]),fixture["declareCallsImmediately"][0]);
 assert_eq!(json!(["sec","state",null,null]),fixture["callsAfterDeclareSettles"][1]);
 let mut subscriptions=SecretSubscriptions::default();
 let other=subscriptions.subscribe("other");
 let first=subscriptions.subscribe("sec");
 let second=subscriptions.subscribe("sec");
 assert_eq!(subscriptions.targets_for_change(&json!({"modId":"sec","key":"a"})),vec![first,second]);
 assert_eq!(subscriptions.targets_for_change(&json!({"modId":"other","key":"x"})),vec![other]);
 assert!(subscriptions.targets_for_change(&json!({"modId":"sec"})).is_empty());
 assert!(subscriptions.targets_for_change(&Value::Null).is_empty());
 subscriptions.unsubscribe("sec",second);
 assert_eq!(subscriptions.targets_for_change(&json!({"modId":"sec","key":"after"})),vec![first]);
 subscriptions.unsubscribe("other",other);
 assert!(subscriptions.targets_for_change(&json!({"modId":"other","key":"x"})).is_empty());
 for key in ["get","has","set"]{
   assert_eq!(secrets_unavailable("export"),fixture["exportContext"][key]["error"]);
 }
}
