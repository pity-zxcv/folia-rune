use serde_json::{Value,json};
use std::collections::HashMap;

pub const RESOLVE_KEEP_MS:f64=600000.0;
pub const RESOLVE_MAX_ENTRIES:usize=1000;

#[derive(Clone)]
struct ResolveEntry{provider_id:String,song:Value,at:f64}

pub struct FoliumResolveCache{
    entries:HashMap<String,ResolveEntry>,
    order:Vec<String>,
}
impl Default for FoliumResolveCache{fn default()->Self{Self::new()}}
impl FoliumResolveCache{
    pub fn new()->Self{Self{entries:HashMap::new(),order:Vec::new()}}
    fn key(provider_id:&str,id:&str)->String{format!("{}\n{}",provider_id,id)}
    /// Reads a kept answer; exact expiry (`>= KEEP_MS`) forgets it. None means nothing is kept.
    pub fn read(&mut self,provider_id:&str,id:&str,now:f64)->Option<Value>{
        let key=Self::key(provider_id,id);
        let entry=self.entries.get(&key)?.clone();
        if now-entry.at>=RESOLVE_KEEP_MS{
            self.entries.remove(&key);
            self.order.retain(|item|item!=&key);
            return None;
        }
        Some(json!({"providerId":entry.provider_id,"song":entry.song,"at":entry.at}))
    }
    pub fn keep(&mut self,provider_id:&str,id:&str,song:Value,now:f64){
        let key=Self::key(provider_id,id);
        self.entries.remove(&key);
        self.order.retain(|item|item!=&key);
        self.entries.insert(key.clone(),ResolveEntry{provider_id:provider_id.into(),song,at:now});
        self.order.push(key);
        if self.order.len()>RESOLVE_MAX_ENTRIES{
            let oldest=self.order.remove(0);
            self.entries.remove(&oldest);
        }
    }
    pub fn forget_where(&mut self,mut drop:impl FnMut(&str)->bool){
        let keys=self.order.iter().filter(|key|self.entries.get(*key).is_some_and(|entry|drop(&entry.provider_id))).cloned().collect::<Vec<_>>();
        for key in keys{self.entries.remove(&key);self.order.retain(|item|item!=&key)}
    }
    pub fn clear(&mut self){self.entries.clear();self.order.clear()}
}
