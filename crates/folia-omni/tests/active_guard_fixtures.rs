use folia_omni::ActiveProviderGuard;
use serde_json::{Value,json};

#[test]
fn active_provider_guard_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/active-guard-fixture.json")).unwrap();
 assert_eq!(fixture["generation"]["afterInvalidation"].as_u64().unwrap(),fixture["generation"]["initial"].as_u64().unwrap()+1);
 assert_eq!(fixture["invalidated"]["error"],json!({"name":"AbortError","message":"Active online provider changed"}));
 assert_eq!(fixture["normal"]["error"],Value::Null);
 let mut guard=ActiveProviderGuard::default();
 for _ in 0..fixture["generation"]["initial"].as_u64().unwrap(){guard.invalidate()}
 let began=guard.begin();
 assert_eq!(guard.settled_error(began,"ag-p","ag-p"),None);
 guard.invalidate();
 assert_eq!(guard.settled_error(began,"ag-p","ag-p"),Some(fixture["invalidated"]["error"].clone()));
 let generation=guard.generation();
 assert_eq!(generation,fixture["generation"]["afterInvalidation"].as_u64().unwrap());
}
