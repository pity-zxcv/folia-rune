use folia_hifi::{HifiTransportAction,hifi_transport_pause,hifi_transport_resume,hifi_transport_seek};
use serde_json::Value;
#[test]
fn hifi_transport_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-transport-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let input=&row["input"];let route=input["route"]=="hifi";let current=input["current"].as_bool().unwrap();let paused=input["paused"].as_bool().unwrap();let action=input["action"].as_str().unwrap();
  let got=match action{
   "resume"=>hifi_transport_resume(route,current,paused),
   "pause"=>hifi_transport_pause(route,current,2.0),
   _=>{let raw=input["arg"].as_str().unwrap();let value=if raw=="NaN"{f64::NAN}else{raw.parse::<f64>().unwrap()};hifi_transport_seek(route,current,value)}
  };
  let calls=&row["calls"];
  let expected=match action{"resume" if calls["play"].as_i64().unwrap()==1=>"resume","pause" if calls["pause"].as_i64().unwrap()==1=>"pause","seek" if !calls["seek"].as_array().unwrap().is_empty()=>"seek",_=>"none"};
  match (&got,expected){
   (HifiTransportAction::Resume{..},"resume") => {},
   (HifiTransportAction::Pause{..},"pause") => {},
   (HifiTransportAction::Seek{target_sec},"seek")=>assert_eq!(*target_sec,calls["seek"][0].as_f64().unwrap(),"{}",row["label"]),
   (HifiTransportAction::None,"none") => {},
   _ => panic!("{} got {:?}, expected {expected}",row["label"],got)
  }
 }
}
