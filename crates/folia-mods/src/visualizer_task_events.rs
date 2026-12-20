use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug,Clone,PartialEq)]
pub struct FoliumTaskEventEmission{pub key:String,pub origin:Value}

/// hostVisualizer's once-per-task event batching. Origins are host DTOs; signatures are the
/// visible value serialized exactly as upstream's JSON.stringify consumer compares them.
#[derive(Default)]
pub struct FoliumVisualizerTaskEvents{
    last_signatures:HashMap<String,String>,
    pending:Vec<(String,Value)>,
    flush_queued:bool,
}

impl FoliumVisualizerTaskEvents{
    pub fn prime(&mut self,key:&str,signature:String){self.last_signatures.insert(key.to_owned(),signature);}
    pub fn note_change(&mut self,key:&str,origin:Value){
        if let Some(index)=self.pending.iter().position(|(existing,_)|existing==key){self.pending.remove(index);}
        self.pending.push((key.to_owned(),origin));
        self.flush_queued=true;
    }
    pub fn flush_queued(&self)->bool{self.flush_queued}
    /// The microtask flush. `signature_of` is host store access; emitted rows preserve pending insertion order.
    pub fn flush(&mut self,mut signature_of:impl FnMut(&str)->Option<String>)->Vec<FoliumTaskEventEmission>{
        self.flush_queued=false;
        let pending=std::mem::take(&mut self.pending);
        let mut out=Vec::new();
        for(key,origin)in pending{
            let Some(signature)=signature_of(&key)else{continue};
            if self.last_signatures.get(&key)==Some(&signature){continue}
            self.last_signatures.insert(key.clone(),signature);
            out.push(FoliumTaskEventEmission{key,origin});
        }
        out
    }
}

pub fn folium_tuning_event_key(mode:&str)->String{format!("tuning:{mode}")}
