use folia_omni::{MediaShimModel,MEDIA_SHIM_TIMEUPDATE_INTERVAL_MS};
use serde_json::Value;
#[test]
fn media_shim_state_machine_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/media-shim-fixture.json")).unwrap();
 assert_eq!(MEDIA_SHIM_TIMEUPDATE_INTERVAL_MS,f["interval"].as_u64().unwrap());
 let mut shim=MediaShimModel::new("hifi:");let mut clock=0.0;
 for row in f["rows"].as_array().unwrap(){
  match row["op"].as_str().unwrap(){
   "begin"=>shim.begin_track("song1"),"badDuration"=>shim.set_duration(0.0),"duration"=>shim.set_duration(200.0),"clock"=>clock=12.3,"sameDuration"=>shim.set_duration(200.0),"changedDuration"=>shim.set_duration(210.0),"playing"|"playingAgain"=>shim.mark_playing(),"tick"=>shim.tick_timeupdate(),"paused"=>{clock=20.0;shim.mark_paused()},"seeked"=>shim.mark_seeked(),"announce"=>shim.announce_start(),"ended"|"endedAgain"=>{if row["op"]=="ended"{clock=999.0}shim.mark_ended(clock)},"reset"=>shim.reset(),_=>{}
  }
  assert_eq!(shim.current_time(clock),row["time"].as_f64().unwrap(),"{} time",row["op"]);
  assert_eq!(if shim.duration().is_nan(){"NaN".into()}else{shim.duration().to_string()},row["duration"].as_str().unwrap(),"{} duration",row["op"]);
  assert_eq!(shim.paused(),row["paused"].as_bool().unwrap());assert_eq!(shim.ended(),row["ended"].as_bool().unwrap());assert_eq!(shim.playback_rate(),row["rate"].as_f64().unwrap());assert_eq!(shim.ready_state(),row["ready"].as_u64().unwrap() as u8);assert_eq!(shim.current_src(),row["src"].as_str().unwrap());
  assert_eq!(usize::from(shim.ticking()),row["timers"].as_u64().unwrap() as usize);
  assert_eq!(shim.take_events(),row["events"].as_array().unwrap().iter().map(|x|x.as_str().unwrap()).collect::<Vec<_>>(),"{} events",row["op"]);
 }
}
