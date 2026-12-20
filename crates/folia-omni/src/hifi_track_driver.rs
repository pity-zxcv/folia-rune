use crate::{HifiClock,HifiClockSync,MAX_EXTRAPOLATION_SEC,MediaShimModel};
use serde_json::Value;

fn valid_duration(duration_sec:Option<f64>)->Option<f64>{duration_sec.filter(|duration|duration.is_finite()&&*duration>0.0)}
fn fvalue(value:&Value)->Option<f64>{value.as_f64()}

/// mpv push age compensation, clamped exactly as the renderer driver does.
pub fn hifi_clock_update_age_sec(sampled_at_ms:Option<f64>,now_wall_ms:f64)->f64{
    sampled_at_ms.filter(|value|value.is_finite()).map_or(0.0,|sampled|((now_wall_ms-sampled)/1000.0).max(0.0).min(MAX_EXTRAPOLATION_SEC))
}

/// Applies one engine-state push. `is_current_track` is the host's track-key check.
pub fn apply_hifi_engine_state(state:&Value,is_current_track:bool,clock:&mut HifiClock,shim:&mut MediaShimModel,now_ms:f64){
    if !is_current_track{return}
    if let Some(duration)=valid_duration(fvalue(&state["durationSec"])){
        if clock.state().duration_sec!=Some(duration){clock.set_duration(Some(duration))}
        shim.set_duration(duration);
    }
    if state["status"].as_str()==Some("ended"){
        if shim.ended(){return}
        let end_sec=valid_duration(fvalue(&state["durationSec"])).unwrap_or_else(||clock.read(now_ms));
        clock.sync(HifiClockSync{position_sec:end_sec,paused:true,duration_sec:None,now_ms,hold_backward:false});
        shim.mark_ended(end_sec);
        return;
    }
    if state["status"].as_str()==Some("playing"){
        if shim.paused(){shim.mark_playing()}
        return;
    }
    if state["paused"].as_bool()==Some(true)&&!shim.paused(){shim.mark_paused()}
}

/// Applies one clock push. `reason == "tick"` does not pull the display backward.
pub fn apply_hifi_clock(update:&Value,is_current_track:bool,clock:&mut HifiClock,shim:&mut MediaShimModel,now_wall_ms:f64){
    if !is_current_track{return}
    let paused=update["paused"].as_bool().unwrap_or(false);
    let age=if paused{0.0}else{hifi_clock_update_age_sec(fvalue(&update["sampledAtMs"]),now_wall_ms)};
    let reason=update["reason"].as_str().unwrap_or("");
    clock.sync(HifiClockSync{
        position_sec:fvalue(&update["positionSec"]).unwrap_or(0.0)+age,
        paused,
        duration_sec:None,
        now_ms:now_wall_ms,
        hold_backward:reason=="tick",
    });
    if reason=="seek"{shim.mark_seeked()}
}
