use serde_json::{Value,json};

pub const PLAYBACK_DECK_ATTRIBUTE:&str="data-playback-deck";

/// Ordered DOM-preserving deck discovery: document query order first, then the active deck if it was not listed.
pub fn find_playback_deck_ids(document_deck_ids:&[String],active_deck_id:Option<&str>)->Vec<String>{
    let mut out=Vec::new();
    for id in document_deck_ids{if !out.contains(id){out.push(id.clone())}}
    if let Some(id)=active_deck_id{
        let id=id.to_owned();
        if !out.contains(&id){out.push(id)}
    }
    out
}

/// The side-effect plan of yielding the Web engine to mpv. Deck/audio-context operations themselves are host effects.
pub fn yield_web_engine_plan(deck_ids:&[String],audio_context_state:Option<&str>)->Vec<String>{
    let mut events=vec!["abort".to_owned()];
    for id in deck_ids{
        events.push(format!("pause {id}"));
        events.push(format!("remove {id} src"));
        events.push(format!("load {id}"));
    }
    if audio_context_state==Some("running"){events.push(format!("suspend {}",audio_context_state.unwrap()))}
    events
}

/// The side-effect plan of returning to the Web engine.
pub fn resume_web_engine_plan(audio_context_state:Option<&str>)->Vec<String>{
    if audio_context_state==Some("suspended"){vec![format!("resume {}",audio_context_state.unwrap())]}else{Vec::new()}
}

/// Route-change decision of the install hook.
pub fn web_engine_route_change_action(previous_route:&str,route:&str)->Option<&'static str>{
    if route==previous_route{return None}
    if route=="hifi"{Some("yield")}else{Some("resume")}
}

/// Inputs selected before `buildSignalPath`: only the engine/probe belonging to the current loaded track are compared.
pub fn select_hifi_signal_inputs(is_hifi_route:bool,track_key:Option<&str>,deferred:bool,engine:&Value,output_probe:&Value,platform:Option<&str>)->Value{
    if !is_hifi_route{return Value::Null}
    let engine_track=engine.get("trackKey").and_then(Value::as_str);
    let engine_for_track=!deferred&&track_key.is_some()&&engine_track==track_key;
    let probe=engine_for_track&&output_probe.get("trackKey").and_then(Value::as_str)==track_key&&platform==Some("linux");
    json!({"engine":if engine_for_track{engine.clone()}else{Value::Null},"probe":if probe{output_probe.get("probe").cloned().unwrap_or(Value::Null)}else{Value::Null}})
}
