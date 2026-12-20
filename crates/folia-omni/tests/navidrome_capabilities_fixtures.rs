use folia_omni::build_navidrome_capabilities;
use serde_json::Value;
#[test]
fn navidrome_capabilities_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/navidrome-capabilities-fixture.json")).unwrap();let row=&f["rows"][0];
 let extensions:Vec<Value>=row["capabilities"]["extensionVersions"].as_object().unwrap().iter().map(|(name,versions)|serde_json::json!({"name":name,"versions":versions})).collect();
 assert_eq!(build_navidrome_capabilities(&extensions,true),row["capabilities"]);
}
