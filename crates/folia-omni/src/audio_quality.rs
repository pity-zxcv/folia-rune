use serde_json::Value;
use std::collections::HashMap;
use url::Url;

pub const AUDIO_QUALITY_LEVELS:[&str;5]=["standard","high","ultra","lossless","hires"];
pub const UNLISTED_AUDIO_QUALITY_LEVELS:[&str;4]=["standard","high","lossless","hires"];
pub const AUDIO_SOURCE_LEVEL_LIMIT:usize=200;

pub fn audio_quality_levels_of(listed:Option<&[String]>)->Vec<String>{
    match listed.filter(|levels|!levels.is_empty()){
        Some(levels)=>AUDIO_QUALITY_LEVELS.iter().filter(|level|levels.iter().any(|listed|listed==*level)).map(|level|(*level).into()).collect(),
        None=>UNLISTED_AUDIO_QUALITY_LEVELS.iter().map(|level|(*level).into()).collect(),
    }
}

pub fn resolve_audio_quality(levels:&[String],preference:&str)->String{
    let rank=AUDIO_QUALITY_LEVELS.iter().position(|level|*level==preference).unwrap_or(0);
    levels.iter().rev().find(|level|AUDIO_QUALITY_LEVELS.iter().position(|candidate|*candidate==level.as_str()).is_some_and(|index|index<=rank)).cloned().unwrap_or_else(||levels.first().cloned().unwrap_or_default())
}

pub fn to_safe_playback_url(url:&str)->&str{
    // Upstream drops comma-separated fallback URLs before the first http(s) candidate and upgrades Netease http.
    let mut normalized=url;
    for (index,_)in url.match_indices(','){
        let rest=&url[index+1..];
        if rest.trim_start().to_ascii_lowercase().starts_with("http://")||rest.trim_start().to_ascii_lowercase().starts_with("https://"){normalized=&url[..index];break}
    }
    let normalized=normalized.trim();
    if normalized.starts_with("http:")&&normalized.contains("music.126.net"){return normalized}
    normalized
}

pub fn normalized_safe_playback_url(url:&str)->String{
    let first=to_safe_playback_url(url);
    if first.starts_with("http:")&&first.contains("music.126.net"){return format!("https:{}",&first[5..])}
    first.into()
}

pub fn audio_source_level_key(url:&str)->String{
    let playback=normalized_safe_playback_url(url);
    Url::parse(&playback).map(|url|url.to_string()).unwrap_or(playback)
}

#[derive(Clone,Debug,PartialEq)]
pub struct HandedOutAudioSource{pub level:String,pub preview:bool,pub clip_start_ms:Option<f64>}

pub struct AudioSourceMetadata{
    entries:HashMap<String,HandedOutAudioSource>,
    order:Vec<String>,
    version:u64,
}
impl Default for AudioSourceMetadata{fn default()->Self{Self::new()}}
impl AudioSourceMetadata{
    pub fn new()->Self{Self{entries:HashMap::new(),order:Vec::new(),version:0}}
    pub fn note(&mut self,url:&str,handed_out:HandedOutAudioSource){
        let key=audio_source_level_key(url);
        self.order.retain(|entry|entry!=&key);
        self.entries.insert(key.clone(),handed_out);
        self.order.push(key);
        if self.order.len()>AUDIO_SOURCE_LEVEL_LIMIT{let oldest=self.order.remove(0);self.entries.remove(&oldest);}
        self.version+=1;
    }
    pub fn level_of(&self,url:&str)->Option<&str>{self.entries.get(&audio_source_level_key(url)).map(|entry|entry.level.as_str())}
    pub fn is_preview(&self,url:&str)->bool{self.entries.get(&audio_source_level_key(url)).is_some_and(|entry|entry.preview)}
    pub fn clip_start_ms(&self,url:&str)->f64{self.entries.get(&audio_source_level_key(url)).and_then(|entry|entry.clip_start_ms).unwrap_or(0.0).max(0.0)}
    pub fn version(&self)->u64{self.version}
}

/// Metadata notation exactly inside `getAudioSource`: a listed served quality wins only when the provider lists it;
/// clip start exists only for positive finite values on a preview.
pub fn handed_out_audio_source(listed_levels:Option<&[String]>,asked_level:&str,source:&Value)->Option<HandedOutAudioSource>{
    let url=source.get("url").and_then(Value::as_str)?;
    if url.is_empty(){return None}
    let served=source.get("quality").and_then(Value::as_str);
    let level=if served.is_some_and(|quality|listed_levels.is_some_and(|levels|levels.iter().any(|level|level==quality))){served.unwrap().into()}else{asked_level.into()};
    let preview=source.get("preview").and_then(Value::as_bool).unwrap_or(false);
    let clip_start_ms=(preview&&source.get("clipStartMs").and_then(Value::as_f64).is_some_and(|value|value.is_finite()&&value>0.0)).then(||source.get("clipStartMs").and_then(Value::as_f64).unwrap());
    Some(HandedOutAudioSource{level,preview,clip_start_ms})
}
