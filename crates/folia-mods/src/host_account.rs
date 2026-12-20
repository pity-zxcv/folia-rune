use ring::digest::{SHA256,digest};
use serde_json::{Value,json};
use std::collections::HashMap;

pub const ACCOUNT_KEY_LENGTH:usize=32;
pub const ACCOUNT_SALT_KEY:&str="folia_folium_account_salt_v1";

/// Where the salt came from on this resolution. Read/write failure reporting itself is deliberately
/// left to the injected host closures, matching upstream's console boundary.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum AccountSaltOutcome{Stored,GeneratedKept,GeneratedTransient}

/// Upstream salt validation: exactly 32 lowercase hexadecimal digits (16 random bytes as hex).
pub fn valid_account_salt(stored:&str)->bool{
    stored.len()==32&&stored.bytes().all(|byte|byte.is_ascii_digit()||(b'a'..=b'f').contains(&byte))
}

/// Resolve the installation salt with storage and randomness injected. A read error is treated as an
/// empty value exactly like upstream; a valid stored value wins; otherwise 16 random bytes are hex
/// encoded and a write failure keeps the salt only for this run.
pub fn resolve_account_salt<R,W,G,E>(read:R,write:W,random_bytes:G)->(String,AccountSaltOutcome)
where
    R:FnOnce()->Result<String,E>,
    W:FnOnce(&str)->Result<(),E>,
    G:FnOnce()->[u8;16],
{
    if let Ok(stored)=read(){
        if valid_account_salt(&stored){return (stored,AccountSaltOutcome::Stored)}
    }
    let bytes=random_bytes();
    let salt=bytes.iter().map(|byte|format!("{byte:02x}")).collect::<String>();
    let outcome=if write(&salt).is_ok(){AccountSaltOutcome::GeneratedKept}else{AccountSaltOutcome::GeneratedTransient};
    (salt,outcome)
}

fn js_string(value:Option<&Value>)->String{match value{None|Some(Value::Null)=>String::new(),Some(Value::String(v))=>v.clone(),Some(Value::Number(v))=>v.to_string(),Some(Value::Bool(v))=>v.to_string(),Some(other)=>other.to_string()}}

pub struct FoliumAccountKeys{salt:String,cached:HashMap<String,String>}
impl FoliumAccountKeys{
    pub fn new(salt:&str)->Self{Self{salt:salt.to_owned(),cached:HashMap::new()}}
    pub fn key_of(&mut self,provider_id:&str,user_id:&Value)->String{
        let id=format!("{provider_id}\n{}",js_string(Some(user_id)));
        if let Some(key)=self.cached.get(&id){return key.clone()}
        let digest=digest(&SHA256,format!("{}\n{}",self.salt,id).as_bytes());
        let key=digest.as_ref().iter().map(|byte|format!("{byte:02x}")).collect::<String>()[..ACCOUNT_KEY_LENGTH].to_owned();
        self.cached.insert(id,key.clone());
        key
    }
}

pub fn folium_account_status(summary:&Value)->&'static str{
    if summary.get("requiresAccount")==Some(&Value::Bool(false)){return "signed-out"}
    if summary.get("user").is_some_and(|user|!user.is_null()){"signed-in"}
    else if summary.get("status").and_then(Value::as_str)==Some("anonymous"){"signed-out"}else{"unknown"}
}

pub fn project_folium_account(summary:&Value,keys:&mut FoliumAccountKeys)->Value{
    let status=folium_account_status(summary);
    let source_user=summary.get("user").filter(|user|!user.is_null());
    let user=if status=="signed-in"{source_user}else{None};
    let mut user_out=None;
    if let Some(user)=user{
        let mut object=serde_json::Map::new();
        object.insert("nickname".into(),json!(js_string(user.get("nickname"))));
        if let Some(avatar)=user.get("avatarUrl").and_then(Value::as_str).filter(|avatar|!avatar.is_empty()){object.insert("avatarUrl".into(),json!(avatar));}
        user_out=Some(Value::Object(object));
    }
    let provider=summary.get("providerId").and_then(Value::as_str).unwrap_or("");
    let key=if let(Some(user),Some(id))=(user,user.and_then(|u|u.get("id"))){Value::String(keys.key_of(provider,id))}else{Value::Null};
    json!({"providerId":provider,"status":status,"user":user_out.unwrap_or(Value::Null),"accountKey":key})
}

pub fn folium_account_signature(summary:&Value)->String{
    let status=folium_account_status(summary);
    if status=="signed-in"{format!("{status}\n{}",js_string(summary.get("user").and_then(|user|user.get("id"))))}else{status.into()}
}

/// Portable state machine behind upstream `installFoliumHostAccount`'s subscription and microtask.
/// The app host still owns zustand subscription, microtask scheduling and event emission; this type
/// owns the exact pending/change-signature semantics that decide what that host must do.
#[derive(Default)]
pub struct FoliumAccountChangeTracker{
    last_signatures:HashMap<String,String>,
    change_pending:bool,
}

impl FoliumAccountChangeTracker{
    pub fn new()->Self{Self::default()}

    /// Upstream installation baseline: pre-existing state is not a change.
    pub fn prime(&mut self,summaries:&[Value]){let _=self.take_signatures(summaries);}

    /// Store subscription decision. `same_accounts` is the host's object-identity comparison of the
    /// accounts map. Returns true only when this notification must schedule the microtask flush.
    pub fn accounts_notification(&mut self,same_accounts:bool)->bool{
        if same_accounts||self.change_pending{return false}
        self.change_pending=true;
        true
    }

    /// Upstream `takeSignatures`: signatures are always brought current; only providers seen before
    /// with a different status/user signature are returned, in summary order.
    pub fn take_signatures(&mut self,summaries:&[Value])->Vec<Value>{
        let mut changed=Vec::new();
        for summary in summaries{
            let provider=summary.get("providerId").and_then(Value::as_str).unwrap_or("").to_owned();
            let signature=folium_account_signature(summary);
            let before=self.last_signatures.insert(provider,signature.clone());
            if before.is_some_and(|before|before!=signature){changed.push(summary.clone())}
        }
        changed
    }

    /// The scheduled microtask. It always clears the pending flag and advances signatures before the
    /// listener check, exactly like upstream; projected states are emitted only when a handler exists.
    pub fn flush_scheduled(&mut self,summaries:&[Value],has_handlers:bool,keys:&mut FoliumAccountKeys)->Vec<Value>{
        self.change_pending=false;
        let changed=self.take_signatures(summaries);
        if changed.is_empty()||!has_handlers{return Vec::new()}
        changed.iter().map(|summary|project_folium_account(summary,keys)).collect()
    }
}
