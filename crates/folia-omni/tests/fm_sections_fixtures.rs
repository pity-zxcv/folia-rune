use folia_omni::{build_personal_fm_sections,DEFAULT_PERSONAL_FM_CATALOG};
use serde_json::Value;
#[test]
fn personal_fm_sections_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/fm-sections-fixture.json")).unwrap();
 let cases:Vec<Vec<&str>>=vec![
  vec![],
  vec!["fm-mode-pick-DEFAULT","fm-scene-pick-NIGHT_EMO","fm-scene-pick-CURE","fm-scene-pick-ROCK","fm-scene-pick-CHINESE"],
  vec!["fm-scene-pick-ROCK","other","fm-scene-pick-JAZZ","fm-mode-pick-EXPLORE"],
 ];
 for (input,want) in cases.iter().zip(fixture.as_array().unwrap()){assert_eq!(serde_json::to_value(build_personal_fm_sections(input,&DEFAULT_PERSONAL_FM_CATALOG)).unwrap(),*want)}
}
