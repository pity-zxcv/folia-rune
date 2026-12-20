use folia_hifi::HifiRouteGuard;
use serde_json::Value;
#[test]
fn hifi_route_guard_lifecycle_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-guard-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let label=row["label"].as_str().unwrap();let mut guard=HifiRouteGuard::default();
  match row["kind"].as_str().unwrap(){
   "leave"=>{
    let input=&row["input"];let (returned,effects)=guard.leave_hifi_route(input["route"]=="hifi",!input["current"].is_null());
    assert_eq!(returned,row["returned"].as_bool().unwrap(),"{label}");assert_eq!(effects.stop_engine,row["effects"]["stop"].as_i64().unwrap()>0,"{label}");assert_eq!(effects.clear_responder,row["effects"]["clear"].as_i64().unwrap()>0,"{label}");assert_eq!(effects.clear_track,row["effects"]["current"].is_null()&&effects.stop_engine,"{label}");assert_eq!(effects.set_route_web,row["effects"]["route"]=="web"&&returned,"{label}");
   }
   "noteRelease"=>{
    let input=&row["input"];let current=input["current"].as_str();let engine=input["engineKey"].as_str();
    assert!(guard.note_unclaimed_hifi_track(true,Some("orphan"),current,"web",None,engine).is_none(),"{label}");
    let (returned,effects)=guard.release_unclaimed_hifi_track(current.is_some(),engine);
    assert_eq!(returned,row["returned"].as_bool().unwrap(),"{label}");assert_eq!(effects.is_some_and(|e|e.stop_engine),row["effects"]["stop"].as_i64().unwrap()>0,"{label}");
   }
   "release"=>{
    if label=="forgetMismatch"{guard.note_unclaimed_hifi_track(true,Some("keep"),None,"web",None,Some("keep"));guard.forget_unclaimed_unless(Some("other"));}
    if label=="claimClears"{guard.note_unclaimed_hifi_track(true,Some("same"),None,"web",None,Some("same"));guard.claim_hifi_track("same");}
    let (returned,effects)=guard.release_unclaimed_hifi_track(false,Some("keep"));
    assert_eq!(returned,row["returned"].as_bool().unwrap(),"{label}");assert_eq!(effects.is_some_and(|e|e.stop_engine),row["effects"]["stop"].as_i64().unwrap()>0,"{label}");
   }
   _=>panic!("bad fixture")
  }
 }
}
