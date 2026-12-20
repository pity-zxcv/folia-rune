use serde_json::{Value,json};
use std::collections::BTreeMap;

#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub struct SourceSwitchTable{pub states:BTreeMap<String,String>,pub generation:u64}

impl SourceSwitchTable{
    pub fn replace(&mut self,states:BTreeMap<String,String>){if self.states!=states{self.states=states;self.generation+=1}}
    pub fn mark_disabled(&mut self,source_id:&str)->Option<(u64,Option<String>)>{
        let before=(self.generation,self.states.get(source_id).cloned());
        if before.1.as_deref()==Some("disabled"){return None}
        self.states.insert(source_id.into(),"disabled".into());
        self.generation+=1;
        Some(before)
    }
    fn rollback(&mut self,source_id:&str,mark:(u64,Option<String>)){
        // Object identity in upstream: any table set since the optimistic one stands. A generation token is the Rust boundary equivalent.
        if self.generation==mark.0+1{
            match mark.1{Some(state)=>{self.states.insert(source_id.into(),state);},None=>{self.states.remove(source_id);}}
            self.generation+=1;
        }
    }
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct SourceSwitchOutcome{
    pub answer:Value,
    pub stopped:bool,
    pub marked_disabled:bool,
    pub rolled_back:bool,
    pub table:SourceSwitchTable,
}

pub fn matching_refusal()->Value{json!({"ok":false,"error":"source-cannot-match-only"})}

/// `switchSourceState` with playback stopping and IPC injected synchronously. Async waiting is the host boundary.
pub fn switch_source_state_with(
    table:&mut SourceSwitchTable,
    source_id:&str,
    state:&str,
    can_match_only:bool,
    mut stop_playback:impl FnMut(&str),
    mut invoke:impl FnMut(&str,&str)->Result<Value,Value>,
)->Result<SourceSwitchOutcome,Value>{
    if state=="matching"&&!can_match_only{
        return Ok(SourceSwitchOutcome{answer:matching_refusal(),stopped:false,marked_disabled:false,rolled_back:false,table:table.clone()})
    }
    let stopped=state!="enabled";
    if stopped{stop_playback(source_id)}
    let mark=if state=="disabled"{table.mark_disabled(source_id)}else{None};
    let marked_disabled=mark.is_some();
    let answer=match invoke(source_id,state){
        Ok(answer)=>answer,
        Err(error)=>{
            if let Some(mark)=mark{table.rollback(source_id,mark)}
            return Err(error)
        }
    };
    let ok=answer.get("ok").and_then(Value::as_bool)==Some(true);
    let mut rolled_back=false;
    if ok{
        if let Some(states)=answer.get("states").and_then(Value::as_object){
            table.replace(states.iter().filter_map(|(id,state)|state.as_str().map(|state|(id.clone(),state.into()))).collect());
        }
    }else if let Some(mark)=mark{
        table.rollback(source_id,mark);
        rolled_back=true;
    }
    Ok(SourceSwitchOutcome{answer,stopped,marked_disabled,rolled_back,table:table.clone()})
}
