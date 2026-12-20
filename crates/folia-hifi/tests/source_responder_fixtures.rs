use folia_hifi::{HifiSourceResponderModel,create_hifi_source_key};
use serde_json::Value;
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn hifi_source_responder_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-responder-fixture.json")).unwrap();let mut r=HifiSourceResponderModel::default();
 assert_eq!(r.read("none",0.0,1.0)["status"],row(&f,"unknown")["status"]);r.register("key",vec![1,2,3,4,5]);
 for(label,offset,length)in[("middle",1.0,3.0),("tailClip",3.0,10.0),("zero",2.0,0.0),("negative",-1.0,1.0),("fraction",1.5,1.0)]{let got=r.read("key",offset,length);let want=row(&f,label);assert_eq!(got["status"],want["status"],"{label}");if want["status"]=="ok"{assert_eq!(got["data"],want["data"],"{label}")}else{assert!(got.get("data").is_none(),"{label}")}}
 assert_eq!(r.has("key"),row(&f,"hasBefore")["out"]);r.unregister("key");assert_eq!(r.has("key"),row(&f,"hasAfter")["out"]);
 let key=create_hifi_source_key();assert_eq!(key.len(),32);assert!(key.bytes().all(|byte|byte.is_ascii_hexdigit()&&!byte.is_ascii_uppercase()));
}
