use folia_ui_rune::{resolve_remote_lyric_line, resolve_stopped_track_handoff_progress, resolve_transition_clock};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
#[test]
fn remote_lyric_line_and_transition_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/remote-line-fixture.json")).unwrap();
 for row in fixture["lyrics"].as_array().unwrap(){
  let empty=Vec::new();let lines=row["input"].as_array().unwrap_or(&empty);
  assert_eq!(norm(&resolve_remote_lyric_line(lines,row["time"].as_f64().unwrap())),norm(&row["out"]),"time {}",row["time"]);
 }
 let cases=[
  (true,f64::NAN,4.0,0.0),(false,1000.0,4.0,2000.0),(true,1000.0,4.0,2000.0),(true,1000.0,4.0,9000.0),(true,1000.0,0.0,9000.0)
 ];
 for (index,(playing,start,duration,now)) in cases.iter().enumerate(){
  assert_eq!(norm(&resolve_transition_clock(*playing,*start,*duration,*now)),norm(&fixture["clock"][index]),"clock {index}");
 }
 assert_eq!(resolve_stopped_track_handoff_progress(None,"a",None,None,9999.0),fixture["stopped"][0].as_f64().unwrap());
 assert_eq!(resolve_stopped_track_handoff_progress(Some("b"),"b",Some(1000.0),Some(4.0),1000.0),fixture["stopped"][1].as_f64().unwrap());
 assert_eq!(resolve_stopped_track_handoff_progress(Some("b"),"a",Some(1000.0),Some(4.0),4999.0),fixture["stopped"][2].as_f64().unwrap());
 assert_eq!(resolve_stopped_track_handoff_progress(Some("b"),"a",Some(1000.0),Some(4.0),5000.0),fixture["stopped"][3].as_f64().unwrap());
 assert_eq!(resolve_stopped_track_handoff_progress(Some("b"),"a",Some(1000.0),Some(4.0),6000.0),fixture["stopped"][4].as_f64().unwrap());
 let _=json!(0);
}
