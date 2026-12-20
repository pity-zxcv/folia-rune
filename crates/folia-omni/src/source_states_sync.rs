use crate::SourceStates;
use serde_json::Value;

#[derive(Debug,Clone,PartialEq)]
pub struct SourceStatesReadDecision{
    pub apply:bool,
    pub has_source_mods:bool,
    pub states:Value,
    pub sources_onboarding:bool,
}

/// The IPC wrapper's normalization: transport failure/`ok:false` is no table at all.
pub fn normalize_source_states_read(response:Option<&Value>)->SourceStatesReadDecision{
    let Some(response)=response.filter(|response|response.get("ok").and_then(Value::as_bool)==Some(true))else{
        return SourceStatesReadDecision{apply:false,has_source_mods:false,states:serde_json::json!({}),sources_onboarding:false}
    };
    SourceStatesReadDecision{
        apply:true,
        has_source_mods:response.get("hasSourceMods").and_then(Value::as_bool)==Some(true),
        states:response.get("states").filter(|value|value.is_object()).cloned().unwrap_or_else(||serde_json::json!({})),
        sources_onboarding:response.get("sourcesOnboarding").and_then(Value::as_bool)==Some(true),
    }
}

/// Initial sync behavior: with a bridge the first unknown table holds onboarding as owed;
/// a failed read intentionally does not replace the current states.
pub fn apply_initial_source_states_read(states:&mut SourceStates,bridge_available:bool,response:Option<&Value>)->bool{
    if !bridge_available{return false}
    states.hold_until_arrive();
    let decision=normalize_source_states_read(response);
    if !decision.apply{return false}
    let entries=decision.states.as_object().map(|object|object.iter().map(|(key,value)|(key.clone(),value.clone())).collect::<Vec<_>>()).unwrap_or_default();
    states.set(&entries,Some(decision.sources_onboarding));
    decision.has_source_mods
}
