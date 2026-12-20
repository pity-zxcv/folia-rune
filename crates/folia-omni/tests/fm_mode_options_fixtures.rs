use folia_omni::{build_personal_fm_matches, read_personal_fm_option, DEFAULT_PERSONAL_FM_CATALOG, PersonalFmSelection};
use serde_json::Value;
fn t(key:&str,_:Option<&str>)->String{key.split('.').next_back().unwrap_or(key).to_string()}
#[test]
fn personal_fm_palette_matching_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/fm-mode-fixture.json")).unwrap();
 let current=PersonalFmSelection{mode:"PRIVATE_RO".into(),scene:None};
 for (query,want) in fixture["queries"].as_object().unwrap(){
  assert_eq!(serde_json::to_value(build_personal_fm_matches(&DEFAULT_PERSONAL_FM_CATALOG,&current,query,t)).unwrap(),*want,"{query}");
 }
 for (input,want) in ["fm-mode-pick-PRIVATE_RO","fm-scene-pick-x","other","fm-mode-pick-"].iter().zip(fixture["read"].as_array().unwrap()){assert_eq!(read_personal_fm_option(input),*want)}
}
