use serde_json::{Value,json};
use std::collections::HashMap;

fn error(message:String)->Value{json!({"name":"Error","message":message})}

/// The access refusal order of `folium.sources`: not being a source mod is named before context availability.
pub fn validate_sources_access(is_source_mod:bool,context:&str,what:&str)->Result<(),Value>{
    if !is_source_mod{return Err(error(format!("not-a-source-mod: {what} is for a mod that declares \"sources\" in mod.json")))}
    if context!="main"{return Err(error(format!("sources-unavailable-in-{context}-context")))}
    Ok(())
}

pub fn resolve_source_host_id(sources:&Value,source_id:&str)->Option<String>{
    sources.as_array()?.iter().find(|source|source.get("localId").and_then(Value::as_str)==Some(source_id)||source.get("id").and_then(Value::as_str)==Some(source_id))
        .and_then(|source|source.get("id").and_then(Value::as_str)).map(str::to_string)
}

pub fn validate_source_page_host_id(host_id:Option<&str>,source_id:&str)->Result<String,Value>{
    host_id.map(str::to_string).ok_or_else(||error(format!("sources.pageStore: \"{source_id}\" is not a source of this mod's mod.json")))
}

/// Per-service page-store cache: either manifest local id or host id reaches the same store and the host factory runs once.
#[derive(Default)]
pub struct FoliumPageStoreCache{stores:HashMap<String,Value>}
impl FoliumPageStoreCache{
    pub fn get_or_insert_with(&mut self,host_id:&str,make:impl FnOnce(&str)->Value)->Value{
        self.stores.entry(host_id.into()).or_insert_with(||make(host_id)).clone()
    }
    pub fn len(&self)->usize{self.stores.len()}
}
