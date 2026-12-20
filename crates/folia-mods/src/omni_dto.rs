use crate::folium_dto::to_folium_lines;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const MAX_COLLECTION_REFS:usize=2000;
pub const FOLIUM_COLLECTION_REF_PREFIX:&str="collection-";

fn truthy(value:Option<&Value>)->bool{match value{None|Some(Value::Null)=>false,Some(Value::Bool(v))=>*v,Some(Value::Number(n))=>n.as_f64()!=Some(0.0),Some(Value::String(s))=>!s.is_empty(),Some(Value::Array(_))|Some(Value::Object(_))=>true}}
fn text_or_null(value:&Value)->Value{value.as_str().filter(|text|!text.trim().is_empty()).map(|text|json!(text)).unwrap_or(Value::Null)}
fn count_or_null(value:&Value)->Value{value.as_f64().filter(|number|number.is_finite()&&*number>=0.0).map(|number|json!(number)).unwrap_or(Value::Null)}
fn js_string(value:&Value)->String{match value{Value::String(s)=>s.clone(),Value::Number(n)=>{let number=n.as_f64().unwrap_or(0.0);if number.fract()==0.0&&number.abs()<9e15{format!("{}",number as i64)}else{format!("{}",number)}},Value::Bool(v)=>v.to_string(),Value::Null=>"null".into(),Value::Array(_)=>String::new(),Value::Object(_)=>"[object Object]".into()}}

pub struct FoliumCollectionRefs{
    by_identity:HashMap<u64,String>,
    order:Vec<String>,
    identities:HashMap<String,u64>,
    counter:u64,
}
impl Default for FoliumCollectionRefs{fn default()->Self{Self::new()}}
impl FoliumCollectionRefs{
    pub fn new()->Self{Self{by_identity:HashMap::new(),order:Vec::new(),identities:HashMap::new(),counter:0}}
    pub fn ref_for(&mut self,identity:u64)->String{
        if let Some(existing)=self.by_identity.get(&identity).cloned().filter(|reference|self.identities.contains_key(reference)){
            self.order.retain(|entry|entry!=&existing);
            self.order.push(existing.clone());
            return existing;
        }
        self.counter+=1;
        let reference=format!("{}{}",FOLIUM_COLLECTION_REF_PREFIX,base36(self.counter));
        self.by_identity.insert(identity,reference.clone());
        self.identities.insert(reference.clone(),identity);
        self.order.push(reference.clone());
        if self.order.len()>MAX_COLLECTION_REFS{
            let oldest=self.order.remove(0);
            self.identities.remove(&oldest);
        }
        reference
    }
    pub fn resolve(&self,reference:&str)->Option<u64>{self.identities.get(reference).copied()}
}
fn base36(mut value:u64)->String{const DIGITS:&[u8]=b"0123456789abcdefghijklmnopqrstuvwxyz";if value==0{return "0".into()}let mut out=Vec::new();while value>0{out.push(DIGITS[(value%36)as usize]);value/=36}out.iter().rev().map(|byte|*byte as char).collect()}

pub fn folium_collection_kind_of(collection:&Value)->Option<&'static str>{
    match collection.get("type").and_then(Value::as_str){Some("album")=>Some("album"),Some("artist")=>Some("artist"),_=>None}
}

pub fn to_folium_collection_with(collection:&Value,catalog_id:Option<&Value>,identity:u64,refs:&mut FoliumCollectionRefs)->Value{
    let Some(kind)=folium_collection_kind_of(collection) else{return Value::Null};
    let name=collection.get("name").and_then(Value::as_str).unwrap_or("").trim();
    if name.is_empty(){return Value::Null}
    let album=kind=="album";
    let artist=if album{
        collection.get("artists").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(|artist|artist.get("name").and_then(Value::as_str).map(str::trim)).filter(|name|!name.is_empty()).collect::<Vec<_>>().join(" / ")
    }else{String::new()};
    let mut out=Map::new();
    out.insert("kind".into(),json!(kind));
    out.insert("source".into(),collection.get("providerId").cloned().unwrap_or(Value::Null));
    out.insert("id".into(),json!(js_string(catalog_id.unwrap_or_else(||collection.get("id").unwrap_or(&Value::Null)))));
    out.insert("name".into(),json!(name));
    out.insert("artist".into(),json!(artist));
    out.insert("coverUrl".into(),text_or_null(collection.get("coverUrl").unwrap_or(&Value::Null)));
    out.insert("description".into(),text_or_null(collection.get("description").unwrap_or(&Value::Null)));
    out.insert("trackCount".into(),if album{count_or_null(collection.get("trackCount").unwrap_or(&Value::Null))}else{Value::Null});
    out.insert("albumCount".into(),if album{Value::Null}else{count_or_null(collection.get("albumCount").unwrap_or(&Value::Null))});
    out.insert("publishedAt".into(),if album{count_or_null(collection.get("publishedAt").unwrap_or(&Value::Null))}else{Value::Null});
    out.insert("ref".into(),json!(refs.ref_for(identity)));
    Value::Object(out)
}

pub fn folium_can_resolve_songs(capabilities:&Value)->bool{
    truthy(capabilities.get("playback"))&&capabilities.get("songDetail").and_then(Value::as_bool)!=Some(false)
}

pub fn to_folium_omni_provider_info(summary:&Value,capabilities:&Value,selected:bool,is_mod_origin:bool)->Value{
    json!({
        "providerId":summary.get("providerId").cloned().unwrap_or(Value::Null),
        "displayName":summary.get("displayName").cloned().unwrap_or(Value::Null),
        "shortName":summary.get("shortName").cloned().unwrap_or(Value::Null),
        "origin":if is_mod_origin{"mod"}else{"host"},
        "selected":selected,
        "configured":truthy(summary.pointer("/availability/configured")),
        "supports":{
            "search":truthy(capabilities.get("search")),
            "resolve":folium_can_resolve_songs(capabilities),
            "lyrics":truthy(capabilities.get("lyrics")),
            "albums":truthy(capabilities.get("albums")),
            "artists":truthy(capabilities.get("artists")),
        }
    })
}

pub fn folium_availability_of(availability:Option<&Value>)->&'static str{
    if availability.and_then(|value|value.get("state")).and_then(Value::as_str)==Some("playable"){return "playable"}
    if availability.and_then(|value|value.get("state")).and_then(Value::as_str)==Some("unavailable"){return "taken-down"}
    if availability.and_then(|value|value.get("reason")).and_then(Value::as_str)==Some("restricted"){return "restricted"}
    "unknown"
}

pub fn to_folium_song_details(song:&Value,availability:Option<&Value>,page_url:Option<&Value>)->Value{
    json!({
        "durationMs":song.get("durationMs").and_then(Value::as_f64).filter(|value|value.is_finite()&&*value>0.0).map(|value|json!(value)).unwrap_or(Value::Null),
        "coverUrl":text_or_null(song.pointer("/album/coverUrl").unwrap_or(&Value::Null)),
        "availability":folium_availability_of(availability),
        "pageUrl":text_or_null(page_url.unwrap_or(&Value::Null)),
    })
}

pub fn to_folium_omni_lyrics(result:&Value)->Value{
    let lines=to_folium_lines(result.pointer("/lyrics/lines"));
    json!({
        "lines":lines,
        "isWordByWord":truthy(result.pointer("/lyrics/isWordByWord"))&&!lines.as_array().is_some_and(Vec::is_empty),
        "isPureMusic":truthy(result.get("isPureMusic")),
    })
}
