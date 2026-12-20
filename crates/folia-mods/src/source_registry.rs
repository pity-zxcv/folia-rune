use crate::source_text::{FoliumSourceTextBook, is_folium_text};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub fn folium_provider_id(id: &str) -> String { format!("folium.{}",id.replace(':',".")) }
pub fn is_folium_provider_id(provider_id:&str)->bool { provider_id.starts_with("folium.") }

pub fn folium_source_host_id(mod_info:&Value,local_id:&str)->Option<String> {
    let mod_id=mod_info.get("id").and_then(Value::as_str)?;
    if let Some(sources)=mod_info.get("sources").and_then(Value::as_array) {
        return sources.iter().find(|source|source.get("localId").and_then(Value::as_str)==Some(local_id))
            .and_then(|source|source.get("id").and_then(Value::as_str)).map(str::to_owned);
    }
    if mod_info.get("sources").is_some() { return None }
    Some(folium_provider_id(&format!("{mod_id}:{local_id}")))
}

pub fn check_folium_source_definition(value:&Value)->Result<(),String> {
    let Some(def)=value.as_object() else { return Err("sources.register requires a source definition".into()) };
    if !def.get("id").and_then(Value::as_str).is_some_and(|id|!id.is_empty()) { return Err("sources.register: id must be the id of a source in mod.json".into()) }
    if !def.get("displayName").is_some_and(is_folium_text) { return Err("sources.register: displayName must be a FoliumText".into()) }
    if def.get("shortName").is_some_and(|short|!is_folium_text(short)) { return Err("sources.register: shortName must be a FoliumText".into()) }
    if !def.get("capabilities").is_some_and(Value::is_object) { return Err("sources.register: capabilities must be an object".into()) }
    Ok(())
}

fn finite(value:&Value)->Option<f64>{value.as_f64().filter(|value|value.is_finite())}

pub struct FoliumSourceEntryData {
    pub mod_id:String,
    pub local_id:String,
    pub host_id:String,
    pub def:Value,
    pub text:FoliumSourceTextBook,
    tells:HashMap<u64,Box<dyn FnMut(&Value)>>,
    next_tell:u64,
    token:u64,
}

impl FoliumSourceEntryData {
    pub fn notice_of(&mut self,value:&Value)->Option<Value> {
        let notice=value.as_object()?;
        let text=notice.get("text")?;
        if !is_folium_text(text) { return None }
        let text_key=self.text.key(text,"notice.text",0).ok().flatten()?;
        let mut out=Map::new();
        out.insert("type".into(),json!(match notice.get("type").and_then(Value::as_str){Some("error")=>"error",Some("success")=>"success",_=>"info"}));
        out.insert("textKey".into(),json!(text_key));
        if let Some(nonce)=notice.get("nonce").and_then(finite) { out.insert("nonce".into(),json!(nonce)); }
        if let Some(duration)=notice.get("durationMs").and_then(finite) { out.insert("durationMs".into(),json!(duration)); }
        Some(Value::Object(out))
    }
}

#[derive(Clone,Debug)]
pub struct FoliumSourceHandle { pub id:String,pub token:u64,pub active:bool }

#[derive(Default)]
pub struct FoliumSourceRegistry {
    entries:HashMap<String,FoliumSourceEntryData>,
    order:Vec<String>,
    next_token:u64,
    listeners:Vec<Box<dyn FnMut()>>,
}

impl FoliumSourceRegistry {
    pub fn register(&mut self,mod_info:&Value,given:&Value,stopped:bool)->Result<FoliumSourceHandle,String> {
        check_folium_source_definition(given)?;
        let local_id=given["id"].as_str().unwrap_or_default().to_owned();
        let Some(host_id)=folium_source_host_id(mod_info,&local_id) else {
            return Err(format!("sources.register: \"{local_id}\" is not a source of this mod's mod.json"));
        };
        if stopped { self.next_token+=1;return Ok(FoliumSourceHandle{id:host_id,token:self.next_token,active:false}) }
        let disabled=mod_info.get("sources").and_then(Value::as_array).and_then(|sources|{
            sources.iter().find(|source|source.get("localId").and_then(Value::as_str)==Some(local_id.as_str()))
        }).and_then(|source|source.get("state").and_then(Value::as_str))==Some("disabled");
        if disabled { self.next_token+=1;return Ok(FoliumSourceHandle{id:host_id,token:self.next_token,active:false}) }
        if self.entries.contains_key(&host_id) { return Err(format!("sources.register: \"{host_id}\" is registered already")) }
        self.next_token+=1;
        let token=self.next_token;
        let mod_id=mod_info.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        // Provider adaptation/application is injected by the host; registration ownership and notice routing are exact here.
        self.entries.insert(host_id.clone(),FoliumSourceEntryData{
            mod_id:mod_id.clone(),local_id,host_id:host_id.clone(),def:given.clone(),text:FoliumSourceTextBook::new(&mod_id,&host_id,&["en"]),tells:HashMap::new(),next_tell:0,token,
        });
        self.order.push(host_id.clone());
        self.notify_listeners();
        Ok(FoliumSourceHandle{id:host_id,token,active:true})
    }
    pub fn unregister(&mut self,handle:&FoliumSourceHandle)->bool {
        if !handle.active || !self.entries.contains_key(&handle.id) { return false }
        if self.entries.get(&handle.id).is_some_and(|entry|entry.token!=handle.token) { return false }
        self.entries.remove(&handle.id);
        self.order.retain(|id|id!=&handle.id);
        self.notify_listeners();
        true
    }
    pub fn unregister_all(&mut self,mod_id:&str) {
        let ids=self.entries.values().filter(|entry|entry.mod_id==mod_id).map(|entry|entry.host_id.clone()).collect::<Vec<_>>();
        for id in ids { self.entries.remove(&id);self.order.retain(|entry|entry!=&id); }
        self.notify_listeners();
    }
    pub fn list_source_ids_of(&self,mod_id:&str)->Vec<String> {
        self.order.iter().filter_map(|id|self.entries.get(id)).filter(|entry|entry.mod_id==mod_id).map(|entry|entry.local_id.clone()).collect()
    }
    pub fn get_snapshot(&self,id:&str)->Option<Value> {
        self.entries.get(id).map(|entry|json!({"id":entry.host_id,"modId":entry.mod_id,"name":entry.local_id}))
    }
    pub fn list_snapshot(&self)->Vec<Value> { self.order.iter().filter_map(|id|self.get_snapshot(id)).collect() }
    pub fn subscribe(&mut self,listener:impl FnMut()+'static) { self.listeners.push(Box::new(listener)) }
    fn notify_listeners(&mut self) {
        let mut listeners=std::mem::take(&mut self.listeners);
        for listener in &mut listeners { listener() }
        self.listeners=listeners;
    }
    pub fn add_notice_tell(&mut self,host_id:&str,tell:impl FnMut(&Value)+'static)->Option<u64> {
        let entry=self.entries.get_mut(host_id)?;
        entry.next_tell+=1;
        entry.tells.insert(entry.next_tell,Box::new(tell));
        Some(entry.next_tell)
    }
    pub fn notify(&mut self,handle:&FoliumSourceHandle,notice:&Value)->bool {
        if !handle.active { return false }
        let Some(entry)=self.entries.get_mut(&handle.id) else { return false };
        if entry.token!=handle.token { return false }
        let Some(told)=entry.notice_of(notice) else { return false };
        let mut tells=std::mem::take(&mut entry.tells);
        for tell in tells.values_mut() { tell(&told) }
        entry.tells=tells;
        true
    }
}

pub fn folium_cover_host_matches(hosts:&Value,hostname:&str)->bool {
    let Some(list)=hosts.as_array() else { return false };
    let names=list.iter().filter_map(Value::as_str).filter(|host|!host.is_empty()).collect::<Vec<_>>();
    let exact=names.iter().filter(|host|!host.starts_with("*.")).map(|host|host.to_lowercase()).collect::<Vec<_>>();
    let suffixes=names.iter().filter(|host|host.starts_with("*.")).map(|host|host[1..].to_lowercase()).collect::<Vec<_>>();
    exact.iter().any(|host|host==hostname)||suffixes.iter().any(|suffix|hostname.ends_with(suffix))
}
