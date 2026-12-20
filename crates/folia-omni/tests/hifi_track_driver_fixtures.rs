use folia_omni::{HifiClock,HifiClockSync,MediaShimModel,apply_hifi_clock,apply_hifi_engine_state};
use serde_json::json;
#[test]
fn hifi_track_driver_matches_upstream_fixture_semantics(){
 let mut clock=HifiClock::new();let mut shim=MediaShimModel::new("hifi:");shim.begin_track("cur");
 clock.sync(HifiClockSync{position_sec:1.0,paused:false,duration_sec:Some(None),now_ms:1000.0,hold_backward:false});
 let wrong=json!({"trackKey":"other","status":"playing","paused":false,"durationSec":9});apply_hifi_engine_state(&wrong,false,&mut clock,&mut shim,1100.0);assert!(shim.paused());assert_eq!(clock.state().duration_sec,None);
 let playing=json!({"trackKey":"cur","status":"playing","paused":false,"durationSec":9});apply_hifi_engine_state(&playing,true,&mut clock,&mut shim,1100.0);assert!(!shim.paused());assert_eq!(shim.duration(),9.0);assert_eq!(clock.state().duration_sec,Some(9.0));
 let paused=json!({"trackKey":"cur","status":"paused","paused":true,"durationSec":9});apply_hifi_engine_state(&paused,true,&mut clock,&mut shim,1100.0);assert!(shim.paused());
 let ended=json!({"trackKey":"cur","status":"ended","paused":true,"durationSec":9});apply_hifi_engine_state(&ended,true,&mut clock,&mut shim,1100.0);assert!(shim.ended());assert_eq!(clock.state().base_sec,9.0);
 shim.begin_track("cur");clock.sync(HifiClockSync{position_sec:1.0,paused:false,duration_sec:Some(Some(9.0)),now_ms:1000.0,hold_backward:false});
 let tick=json!({"trackKey":"cur","positionSec":2.0,"paused":false,"sampledAtMs":9000.0,"reason":"tick"});apply_hifi_clock(&tick,true,&mut clock,&mut shim,10000.0);assert_eq!(clock.state().base_sec,3.0);
 let tick_paused=json!({"trackKey":"cur","positionSec":2.0,"paused":true,"sampledAtMs":9000.0,"reason":"tick"});apply_hifi_clock(&tick_paused,true,&mut clock,&mut shim,20000.0);assert_eq!(clock.state().base_sec,2.0);assert!(clock.state().paused);
 shim.take_events();let seek=json!({"trackKey":"cur","positionSec":5.0,"paused":false,"sampledAtMs":1000.0,"reason":"seek"});apply_hifi_clock(&seek,true,&mut clock,&mut shim,2000.0);assert!(shim.take_events().contains(&"seeked"));assert_eq!(clock.state().base_sec,6.0);
}
