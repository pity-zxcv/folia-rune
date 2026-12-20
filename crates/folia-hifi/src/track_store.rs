use serde_json::{Value,json};

/// zustand's current/load-store slice. Clock/media-shim synchronization is performed by the host.
#[derive(Clone,Debug,Default)]
pub struct HifiTrackStoreModel{
    pub current:Value,
    pub load_state:String,
    pub load_error:Value,
    pub source_spec:Value,
    pub next:Value,
    attempt:u64,
}

impl HifiTrackStoreModel{
    pub fn new()->Self{Self{current:Value::Null,load_state:"idle".into(),load_error:Value::Null,source_spec:Value::Null,next:Value::Null,attempt:0}}
    /// A new current track resets every patchable field before applying the patch, with default `loading`.
    pub fn show_track(&mut self,track:Value,patch:&Value){
        self.current=track;self.load_state="loading".into();self.load_error=Value::Null;self.source_spec=Value::Null;self.next=Value::Null;
        if let Some(object)=patch.as_object(){for(key,value)in object{match key.as_str(){"loadState"=>self.load_state=value.as_str().unwrap_or("loading").into(),"loadError"=>self.load_error=value.clone(),"sourceSpec"=>self.source_spec=value.clone(),"next"=>self.next=value.clone(),_=>{}}}}
    }
    /// Clearing also resets every patchable field before applying the patch, with default `idle`.
    pub fn clear_track(&mut self,patch:&Value){
        self.current=Value::Null;self.load_state="idle".into();self.load_error=Value::Null;self.source_spec=Value::Null;self.next=Value::Null;
        if let Some(object)=patch.as_object(){for(key,value)in object{match key.as_str(){"loadState"=>self.load_state=value.as_str().unwrap_or("idle").into(),"loadError"=>self.load_error=value.clone(),"sourceSpec"=>self.source_spec=value.clone(),"next"=>self.next=value.clone(),_=>{}}}}
    }
    pub fn next_attempt(&mut self)->u64{self.attempt+=1;self.attempt}
    pub fn is_current_attempt(&self,id:u64)->bool{id==self.attempt}
    pub fn is_current_track_key(&self,track_key:Option<&str>)->bool{track_key.is_some()&&self.current.get("trackKey").and_then(Value::as_str)==track_key}
    pub fn to_json(&self)->Value{json!({"current":self.current,"loadState":self.load_state,"loadError":self.load_error,"sourceSpec":self.source_spec,"next":self.next})}
}
