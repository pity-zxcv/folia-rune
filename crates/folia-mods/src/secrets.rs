use serde_json::{Value,json};
use std::collections::BTreeMap;

pub const FOLIUM_SECRET_MAX_BYTES:usize=8*1024;

/// Declaration chaining state: every later secret call waits for all declarations sent so far for that mod.
#[derive(Default)]
pub struct SecretDeclarations{pending:BTreeMap<String,u64>}

impl SecretDeclarations{
    /// Returns the declaration IPC payload to send immediately, or none for an empty declaration.
    pub fn declare(&mut self,mod_id:&str,keys:&[String])->Option<(String,Vec<String>)>{
        if keys.is_empty(){return None}
        *self.pending.entry(mod_id.into()).or_insert(0)+=1;
        Some((mod_id.into(),keys.to_vec()))
    }
    pub fn settle_declaration(&mut self,mod_id:&str){
        if let Some(pending)=self.pending.get_mut(mod_id){
            *pending=pending.saturating_sub(1);
            if *pending==0{self.pending.remove(mod_id);}
        }
    }
    pub fn call_waits(&self,mod_id:&str)->bool{self.pending.get(mod_id).copied().unwrap_or(0)>0}
}

pub fn secret_call_error(error:Option<&str>)->Value{json!({"name":"Error","message":error.unwrap_or("folium-call-failed")})}
pub fn secrets_unavailable(context:&str)->Value{json!({"name":"Error","message":format!("secrets-unavailable-in-{context}-context")})}

/// Fan-out state of `subscribeFoliumSecretChanges`; callback execution and the bridge subscription are host effects.
#[derive(Default)]
pub struct SecretSubscriptions{next:u64,listeners:BTreeMap<String,Vec<u64>>}

impl SecretSubscriptions{
    pub fn subscribe(&mut self,mod_id:&str)->u64{
        self.next+=1;
        let id=self.next;
        self.listeners.entry(mod_id.into()).or_default().push(id);
        id
    }
    pub fn unsubscribe(&mut self,mod_id:&str,id:u64){
        if let Some(listeners)=self.listeners.get_mut(mod_id){
            listeners.retain(|listener|*listener!=id);
            if listeners.is_empty(){self.listeners.remove(mod_id);}
        }
    }
    /// Listener ids to invoke for one bridge notice; malformed notices are dropped exactly as upstream.
    pub fn targets_for_change(&self,change:&Value)->Vec<u64>{
        match (change.get("modId").and_then(Value::as_str),change.get("key").and_then(Value::as_str)){
            (Some(mod_id),Some(_))=>self.listeners.get(mod_id).cloned().unwrap_or_default(),
            _=>Vec::new(),
        }
    }
}
