use folia_ui_rune::{ponder_target_catalog,ponder_target_definition,ponder_target_definitions};
use serde_json::Value;
#[test]
fn embedded_ponder_target_catalog_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/ponder-catalog-fixture.json")).unwrap();
 let embedded=ponder_target_catalog();
 assert_eq!(embedded,f);
 let definitions=ponder_target_definitions();
 assert_eq!(definitions.len(),f["count"].as_u64().unwrap() as usize);
 for row in f["targets"].as_array().unwrap(){assert_eq!(ponder_target_definition(row["definition"]["id"].as_str().unwrap()),row["definition"])}
 assert!(ponder_target_definition("missing").is_null());
}
