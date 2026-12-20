use folia_ui_rune::{PonderHoldModel,PONDER_HOLD_DURATION_MS};
use serde_json::Value;
#[test]
fn ponder_hold_model_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/ponder-hold-fixture.json")).unwrap();
 assert_eq!(PONDER_HOLD_DURATION_MS,f["duration"].as_u64().unwrap());
 let mut hold=PonderHoldModel::new(f["duration"].as_f64().unwrap());
 for row in f["rows"].as_array().unwrap(){
  let time=row["time"].as_f64().unwrap();let result=match row["op"].as_str().unwrap(){"press"=>Some(hold.press(time)),"release"=>Some(hold.release()),"fire"=>{hold.advance(time);None},op=>panic!("{op}")};
  assert_eq!(result.map(serde_json::Value::Bool).unwrap_or(Value::Null),row["result"]);
  assert_eq!(hold.full_count(),row["full"].as_u64().unwrap() as usize,"{row}");
  assert_eq!(hold.pending(),row["pending"].as_u64().unwrap() as usize,"{row}");
 }
}
