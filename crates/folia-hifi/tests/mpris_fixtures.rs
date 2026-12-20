use folia_hifi::{mpris_status_of,read_mpris_artwork_decision};
use serde_json::Value;
#[test]
fn mpris_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-mpris-fixture.json")).unwrap();
 for row in f["statuses"].as_array().unwrap(){assert_eq!(mpris_status_of(row["playerState"].as_str().unwrap(),row["stage"].as_bool().unwrap()),row["out"].as_str().unwrap())}
 for row in f["artRows"].as_array().unwrap(){
  let(label,url,body)=match row["label"].as_str().unwrap(){
   "jpeg"=>("jpeg","blob:x",Ok(Some((vec![1,2,3],"image/jpeg".into())))),"png"=>("png","blob:x",Ok(Some((vec![1],"image/png".into())))),"badtype"=>("badtype","blob:x",Ok(Some((vec![1],"image/svg+xml".into())))),"empty"=>("empty","blob:x",Ok(Some((vec![],"image/png".into())))),"httpFallback"=>("httpFallback","https://x/c.jpg",Ok(Some((vec![],"text/plain".into())))),"notHttpFallback"=>("notHttpFallback","blob:x",Ok(Some((vec![],"text/plain".into())))),_=>("fail","https://x/c.jpg",Err(()))};
  let _=label;assert_eq!(read_mpris_artwork_decision(url,body),row["out"]);
 }
}
