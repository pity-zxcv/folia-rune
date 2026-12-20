use folia_hifi::{BUSY_RETRY_COUNT,HifiLoadJobIdentity,HifiLoadLifecycle,busy_retries_left,busy_retry_continue,can_adopt_hifi_running_snapshot,hifi_gapless_begin_adoption,hifi_load_start_sec,hifi_source_request,song_duration_sec};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn hifi_track_load_pure_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-trackpure-fixture.json")).unwrap();
 for(x,label)in[(None,"duration:undefined"),(Some(0.0),"duration:0"),(Some(-1.0),"duration:-1"),(Some(f64::NAN),"duration:NaN"),(Some(1234.0),"duration:1234")]{assert_eq!(song_duration_sec(x),row(&f,label)["out"].as_f64(),"{label}")}
 for(start,dur,label)in[(-1.0,None,"start:-1/null"),(0.0,None,"start:0/null"),(5.0,None,"start:5/null"),(9.4,Some(10.0),"start:9.4/10"),(9.5,Some(10.0),"start:9.5/10"),(9.6,Some(10.0),"start:9.6/10"),(f64::INFINITY,Some(10.0),"start:Infinity/10")]{assert_eq!(hifi_load_start_sec(start,dur),row(&f,label)["out"].as_f64().unwrap(),"{label}")}
 let local=json!({"kind":"local","file":{"size":1,"type":"audio/flac"},"localSong":{"mimeType":"","fileName":"a.flac"}});assert_eq!(hifi_source_request(&local,Some("key")),row(&f,"localSource")["out"]);
 let nav=json!({"kind":"navidrome","streamUrl":"url","carrier":{"navidromeData":{"id":"n1","suffix":"flac"}}});assert_eq!(hifi_source_request(&nav,None),row(&f,"navidromeSource")["out"]);
}


#[test]
fn hifi_load_lifecycle_matches_upstream_timing_and_gates(){
 let mut life=HifiLoadLifecycle::default();
 life.retire_source_key("old-z");
 life.retire_source_key("old-a");
 life.retire_source_key("old-z");
 assert!(life.retirements_pending());
 assert_eq!(life.unregister_retired_sources(Some("old-b")),vec!["old-z","old-a"]);
 assert!(!life.retirements_pending());

 let job=HifiLoadJobIdentity::new(7,"track-a");
 life.defer(job.clone());
 assert_eq!(life.deferred_job_to_load(Some("track-a"),"loading",|attempt|attempt==7),None);
 assert_eq!(life.deferred_job_to_load(Some("track-b"),"deferred",|attempt|attempt==7),None);
 assert_eq!(life.deferred_job_to_load(Some("track-a"),"deferred",|attempt|attempt==8),None);
 assert_eq!(life.take_deferred_for_load(Some("track-a"),"deferred",|attempt|attempt==7),Some(job.clone()));
 assert_eq!(life.take_deferred_for_load(Some("track-a"),"deferred",|attempt|attempt==7),None);

 life.note_device_busy(job.clone());
 assert!(life.waiting_for_device(Some("track-a"),Some("track-a"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==7));
 assert!(!life.waiting_for_device(None,Some("track-a"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==7));
 assert!(!life.waiting_for_device(Some("track-a"),Some("track-b"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==7));
 assert!(!life.waiting_for_device(Some("track-a"),Some("track-a"),"failed",Some("OTHER"),|attempt|attempt==7));
 assert!(!life.waiting_for_device(Some("track-a"),Some("track-a"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==8));
 assert_eq!(life.take_busy_retry(Some("track-a"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==7),Some(job));
 assert_eq!(life.take_busy_retry(Some("track-a"),"failed",Some("DEVICE_BUSY"),|attempt|attempt==7),None);

 assert_eq!(busy_retries_left(6000,Some(0)),BUSY_RETRY_COUNT);
 assert_eq!(busy_retries_left(6001,Some(0)),0);
 assert_eq!(busy_retries_left(10,None),0);
 let mut retries=BUSY_RETRY_COUNT;
 assert!(busy_retry_continue(&mut retries,true,true));
 assert_eq!(retries,2);
 assert!(!busy_retry_continue(&mut retries,false,true));
 assert_eq!(retries,2);
 assert!(!busy_retry_continue(&mut retries,true,false));
 assert_eq!(retries,2);
 assert!(busy_retry_continue(&mut retries,true,true));
 assert!(busy_retry_continue(&mut retries,true,true));
 assert!(!busy_retry_continue(&mut retries,true,true));
}


#[test]
fn hifi_begin_adoption_gates_match_upstream(){
 let snapshot=json!({"processRunning":true,"trackKey":"track","songKey":"song","status":"paused","sourceKind":"local","localSourceKey":"source"});
 assert!(can_adopt_hifi_running_snapshot(Some(&snapshot),"song","local"));
 for(label,edit)in[
  ("not-running",json!({"processRunning":false})),
  ("null-track",json!({"trackKey":null})),
  ("wrong-song",json!({"songKey":"other"})),
  ("idle",json!({"status":"idle"})),
  ("wrong-source",json!({"sourceKind":"navidrome"})),
  ("null-local-key",json!({"localSourceKey":null})),
 ]{
  let mut changed=snapshot.clone();
  for(key,value)in edit.as_object().unwrap(){changed[key]=value.clone()}
  assert!(!can_adopt_hifi_running_snapshot(Some(&changed),"song","local"),"{label}");
 }
 assert!(!can_adopt_hifi_running_snapshot(None,"song","local"));
 // Navidrome adoption does not require a local responder key.
 let nav=json!({"processRunning":true,"trackKey":"track","songKey":"song","status":"playing","sourceKind":"navidrome","localSourceKey":null});
 assert!(can_adopt_hifi_running_snapshot(Some(&nav),"song","navidrome"));

 let promoted=json!({"promotedByGapless":true,"songKey":"song","origin":"local"});
 assert!(hifi_gapless_begin_adoption(Some(&promoted),"song","local",true));
 assert!(!hifi_gapless_begin_adoption(Some(&promoted),"song","local",false));
 assert!(!hifi_gapless_begin_adoption(Some(&promoted),"other","local",true));
 assert!(!hifi_gapless_begin_adoption(Some(&promoted),"song","navidrome",true));
 assert!(!hifi_gapless_begin_adoption(Some(&json!({"promotedByGapless":false,"songKey":"song","origin":"local"})),"song","local",true));
 assert!(!hifi_gapless_begin_adoption(None,"song","local",true));
}
