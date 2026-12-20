use serde_json::{Value,json};

/// Synchronous model of the mods-window switch orchestration. Async IPC and store refresh are host callbacks.
pub fn switch_mod_on_with(
    mod_info:&Value,
    on:bool,
    mut toggle_mod:impl FnMut(&str,bool)->Value,
    mut switch_source:impl FnMut(&str,&str)->Value,
    mut refresh:impl FnMut(),
)->Value{
    let mod_id=mod_info.get("id").and_then(Value::as_str).unwrap_or("");
    let empty=Vec::new();
    let sources=mod_info.get("sources").and_then(Value::as_array).unwrap_or(&empty);
    if sources.is_empty(){return toggle_mod(mod_id,on)}
    if on&&mod_info.get("enabled").and_then(Value::as_bool)!=Some(true){
        let answer=toggle_mod(mod_id,true);
        if answer.get("ok").and_then(Value::as_bool)!=Some(true){return answer}
    }
    let wanted=if on{"enabled"}else{"disabled"};
    let targets=sources.iter().filter(|source|{
        if on{mod_info.get("sourcesOff").and_then(Value::as_bool)==Some(true)}
        else{source.get("state").and_then(Value::as_str)!=Some("disabled")}
    }).collect::<Vec<_>>();
    let mut failure=None;
    for source in &targets{
        let id=source.get("id").and_then(Value::as_str).unwrap_or("");
        let answer=switch_source(id,wanted);
        if answer.get("ok").and_then(Value::as_bool)!=Some(true)&&failure.is_none(){failure=Some(answer)}
    }
    if !targets.is_empty(){refresh()}
    failure.unwrap_or_else(||json!({"ok":true}))
}
