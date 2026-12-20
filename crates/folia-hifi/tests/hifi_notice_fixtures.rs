use folia_core::{OnlineId,Track};
use folia_hifi::HifiWebRouteNotice;
use serde_json::Value;
use std::path::PathBuf;
fn track(input:&Value)->Option<Track>{
 if input.is_null(){return None}
 let online=if input.get("isLocal").and_then(Value::as_bool)==Some(true){None}else{input.get("source").and_then(Value::as_str).map(|provider|OnlineId{provider:provider.into(),id:input["id"].as_str().unwrap().into()})};
 Some(Track{id:1,path:if online.is_none(){PathBuf::from("x.mp3")}else{PathBuf::new()},title:"n".into(),artist:None,album:None,album_artist:None,track_no:None,disc_no:None,duration:1.0,online,online_info:None,cover_url:None,replay_gain:None,bpm:None,explicit:false,mtime:0,has_embedded_lyrics:false})
}
#[test]
fn hifi_web_route_notice_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-notice-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let input=&row["input"];let song=track(&input["song"]);let mut notice=HifiWebRouteNotice::default();
  let platform=input["platform"].as_str();
  let call=|notice:&mut HifiWebRouteNotice|notice.maybe_show(song.as_ref(),input["player"].as_str().unwrap(),input["enabled"].as_bool().unwrap(),input["supported"].as_bool().unwrap(),input["runtime"].as_bool().unwrap(),input["exclusive"].as_bool().unwrap(),platform,|key:&str|key.into());
  let first=call(&mut notice);
  assert_eq!(first,if row["first"].is_null(){None}else{Some(row["first"].clone())},"{}",row["label"]);
  let second=call(&mut notice);
  if first.is_some(){assert!(second.is_none(),"shown once {}",row["label"])}
 }
}
