use folia_mods::{is_empty_mods_query,parse_mods_query,toggle_mods_query_token};
use serde_json::Value;
#[test]
fn mods_query_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/mods-query-fixture.json")).unwrap();
 assert_eq!(parse_mods_query("  "),fixture["empty"]);
 assert_eq!(parse_mods_query(" Foo @enabled @CATEGORY:Tools bar @updates @enabled @category:last "),fixture["mixed"]);
 assert_eq!(parse_mods_query("@wat @enabledx x"),fixture["unknownAt"]);
 assert_eq!(is_empty_mods_query(&parse_mods_query(" ")),fixture["emptyChecks"]["empty"].as_bool().unwrap());
 assert_eq!(is_empty_mods_query(&parse_mods_query("x")),fixture["emptyChecks"]["filled"].as_bool().unwrap());
 for (input,token,key) in [("foo bar","@enabled","toggleAdd"),("foo @enabled bar","@enabled","toggleRemove"),("foo @ENABLED bar","@enabled","toggleCase"),("foo @category:old bar","@category:new","replaceCategory"),("foo @category:new bar","@category:new","removeCategory")]{assert_eq!(toggle_mods_query_token(input,token),fixture[key].as_str().unwrap())}
}
