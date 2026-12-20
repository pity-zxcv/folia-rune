use folia_omni::{DailyRecommendationChoice,DailyRecommendationModeState};
use serde_json::Value;
#[test]
fn daily_recommendation_load_decision_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/daily-recommendation-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let input=&row["input"];
  let mut state=DailyRecommendationModeState{mode:input["mode"].as_str().unwrap().into(),style_selection:Some(serde_json::json!({"style":{"id":"old"}}))};
  let choice=state.begin_preferred_load(input["capability"].as_bool().unwrap());
  let event=match choice{DailyRecommendationChoice::Style=>{state.finish_style_load(Some(serde_json::json!({"style":{"id":"s"}})));"style"},DailyRecommendationChoice::Default=>"default"};
  assert_eq!(event,row["events"][0].as_str().unwrap(),"{}",input["label"]);
  assert_eq!(state.style_selection.as_ref(),row.get("selection").and_then(|v|if v.is_null(){None}else{Some(v)}),"{}",input["label"]);
 }
}
