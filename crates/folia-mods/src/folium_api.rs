use crate::{folium_event_types, folium_kinds};
use regex::Regex;
use serde_json::{Value,json};
use std::sync::LazyLock;

pub const FOLIUM_HOST_MAJOR:u64=2;
pub const FOLIUM_HOST_MINOR:u64=2;
pub const FOLIUM_ONE_MAJOR:u64=1;
pub const FOLIUM_ONE_MINOR:u64=10;

static RPC_NAME:LazyLock<Regex>=LazyLock::new(||Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$").unwrap());

fn error(message:String)->Value{json!({"name":"Error","message":message})}
fn type_error(message:&str)->Value{json!({"name":"TypeError","message":message})}

/// JS `String(id)` for the inert handle; Rust callers pass `None` for an absent/`undefined` id.
pub fn inert_folium_handle_id(mod_id:&str,id:Option<&str>)->String{format!("{mod_id}:{}",id.unwrap_or("undefined"))}

pub fn unavailable_context_error(what:&str,context:&str)->Value{error(format!("{what}-unavailable-in-{context}-context"))}
pub fn unwrap_call_error(error_text:Option<&str>)->Value{error(error_text.unwrap_or("folium-call-failed").into())}

pub fn folium_api_version(folium_manifest:u64)->(u64,u64){
    if folium_manifest==2{(FOLIUM_HOST_MAJOR,FOLIUM_HOST_MINOR)}else{(FOLIUM_ONE_MAJOR,FOLIUM_ONE_MINOR)}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum EventSubscriptionDecision{Subscribe,Inert}
pub fn validate_event_subscription(event_type:&str,experimental_optins:&[String],stopped:bool)->Result<EventSubscriptionDecision,Value>{
    let types=folium_event_types();
    let Some(row)=types.get(event_type)else{return Err(error(format!("unknown-event:{event_type}")))};
    if let Some(needed)=row.get("experimental").and_then(Value::as_str){
        if !experimental_optins.iter().any(|name|name==needed){
            return Err(error(format!("experimental-not-declared:{needed} (add it to \"experimental\" in mod.json)")));
        }
    }
    Ok(if stopped{EventSubscriptionDecision::Inert}else{EventSubscriptionDecision::Subscribe})
}

pub fn validate_rpc_listener(name:&str,listener_is_function:bool,context:&str,stopped:bool)->Result<bool,Value>{
    if !RPC_NAME.is_match(name){return Err(error("rpc.on requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/".into()))}
    if !listener_is_function{return Err(type_error("rpc.on requires a listener function"))}
    Ok(context=="main"&&!stopped)
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum RegistryRegistrationDecision{Register,Inert}
pub fn validate_registry_registration(kind_name:&str,permissions:&[String],context:&str,stopped:bool)->Result<RegistryRegistrationDecision,Value>{
    let kinds=folium_kinds();
    let Some(kind)=kinds.get(kind_name)else{return Err(error(format!("unknown registry kind:{kind_name}")))};
    if let Some(permission)=kind.get("permission").and_then(Value::as_str){
        if !permissions.iter().any(|held|held==permission){return Err(error(format!("permission-denied:{permission}")))}
    }
    let inert=(kind.get("uiOnly").and_then(Value::as_bool)==Some(true)&&context!="main")||stopped;
    Ok(if inert{RegistryRegistrationDecision::Inert}else{RegistryRegistrationDecision::Register})
}
