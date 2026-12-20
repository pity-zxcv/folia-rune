use serde_json::{Value,json};

pub fn hifi_gapless_pair(after_track_key:&str,song_key:&str)->String{format!("{after_track_key}>{song_key}")}

/// `canQueueAfter`: route/current-key/load-state and promoted-token gate.
pub fn can_queue_hifi_after(is_hifi_route:bool,current_track_key:Option<&str>,after_track_key:&str,load_state:&str,promoted_by_gapless:bool)->bool{
    is_hifi_route&&current_track_key==Some(after_track_key)&&load_state=="ready"&&!promoted_by_gapless
}

/// `forgetSourceOf`'s unregister decision: keep the file when mpv promoted this same local source.
pub fn should_forget_hifi_source(slot_local_source_key:Option<&str>,current_local_source_key:Option<&str>)->bool{
    slot_local_source_key.is_some()&&slot_local_source_key!=current_local_source_key
}

/// The synchronous promote/drop portion of `promoteHifiNextIfStarted`; async source-spec loading,
/// responder unregister, clock/shim writes and IPC are host boundaries.
pub fn promote_hifi_next_decision(is_hifi_route:bool,state:&Value,current:&Value,next:&Value,clearing:&Value)->Value{
    let state_key=state.get("trackKey").and_then(Value::as_str);
    if state_key.is_none()||!is_hifi_route{return json!({"promoted":false})}
    let state_key=state_key.unwrap();
    let slot=if next.get("trackKey").and_then(Value::as_str)==Some(state_key){Some(next)}else if clearing.get("trackKey").and_then(Value::as_str)==Some(state_key){Some(clearing)}else{None};
    let Some(slot)=slot else{return json!({"promoted":false})};
    if current.is_null()||current.get("trackKey").and_then(Value::as_str)==Some(state_key){return json!({"promoted":false})}
    let mut track=slot.clone();
    if let Some(object)=track.as_object_mut(){
        object.remove("source");
        object.insert("promotedByGapless".into(),Value::Bool(true));
    }
    json!({"promoted":true,"track":track,"clock":{"positionSec":state.get("positionSec").cloned().unwrap_or(Value::Null),"paused":state.get("paused").cloned().unwrap_or(Value::Bool(false)),"durationSec":state.get("durationSec").cloned().unwrap_or(Value::Null)},"loadState":"ready","unregisterPreviousLocalSource":current.get("localSourceKey").is_some_and(|key|!key.is_null())&&current.get("localSourceKey")!=slot.get("localSourceKey")})
}
