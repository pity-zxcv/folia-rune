use serde_json::{Value,json};
use std::collections::HashMap;

pub const EQUALIZER_WRITE_MIN_INTERVAL_MS:u64=1000;
pub const EQUALIZER_WRITES_PER_MINUTE:usize=20;
pub const EQUALIZER_MINUTE_MS:u64=60_000;
pub const FOLIUM_EQUALIZER_PRESET_IDS:[&str;6]=["flat","lofi","radio","hall","vocal","bass"];
pub const FOLIUM_EQUALIZER_CUSTOM_IDS:[&str;2]=["custom1","custom2"];

fn invalid(problem:&str)->Value{json!({"name":"TypeError","message":format!("invalid-arguments: {problem}")})}

pub fn validate_equalizer_mode(mode:&Value)->Result<Value,Value>{
    if !mode.is_object(){return Err(invalid("mode must be { kind, id }"))}
    let Some(kind)=mode.get("kind").and_then(Value::as_str)else{return Err(invalid("mode.kind must be a string"))};
    if kind=="mod"{return Err(invalid("a curve of your own is put in place with applyCurve, not setMode"))}
    if kind=="preset"||kind=="custom"{
        let Some(id)=mode.get("id").and_then(Value::as_str)else{return Err(invalid("mode.id must be a string"))};
        return Ok(json!({"kind":kind,"id":id}))
    }
    Ok(json!({"kind":kind,"id":mode.get("id").and_then(Value::as_str).unwrap_or("")}))
}

pub fn validate_equalizer_gains(gains:&Value,bands:usize)->Result<Vec<f64>,Value>{
    let Some(items)=gains.as_array()else{return Err(invalid(&format!("gains must be an array of 1-{bands} numbers")))};
    if items.is_empty()||items.len()>bands{return Err(invalid(&format!("gains must be an array of 1-{bands} numbers")))}
    let mut out=Vec::new();
    for (index,gain) in items.iter().enumerate(){
        let Some(gain)=gain.as_f64().filter(|gain|gain.is_finite())else{return Err(invalid(&format!("gains[{index}] must be a finite number")))};
        out.push(gain);
    }
    Ok(out)
}

#[derive(Default)]
pub struct FoliumEqualizerWriteLimits{writes:HashMap<String,Vec<u64>>}
impl FoliumEqualizerWriteLimits{
    pub fn within_allowance(&mut self,mod_id:&str,now:u64)->bool{
        let recent=self.writes.entry(mod_id.into()).or_default();
        recent.retain(|at|now.saturating_sub(*at)<EQUALIZER_MINUTE_MS);
        if recent.last().is_some_and(|last|now.saturating_sub(*last)<EQUALIZER_WRITE_MIN_INTERVAL_MS){return false}
        recent.len()<EQUALIZER_WRITES_PER_MINUTE
    }
    pub fn count_write(&mut self,mod_id:&str,now:u64){self.writes.entry(mod_id.into()).or_default().push(now)}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum EqualizerWriteOutcome{OkWrite,OkNoChange,Stopped,UnknownMode,PanelOpen,RateLimited}
pub fn equalizer_write_outcome(stopped:bool,has_mode:bool,would_change:bool,writable:bool,within_allowance:bool)->EqualizerWriteOutcome{
    if stopped{return EqualizerWriteOutcome::Stopped}
    if !has_mode{return EqualizerWriteOutcome::UnknownMode}
    if !would_change{return EqualizerWriteOutcome::OkNoChange}
    if !writable{return EqualizerWriteOutcome::PanelOpen}
    if !within_allowance{return EqualizerWriteOutcome::RateLimited}
    EqualizerWriteOutcome::OkWrite
}
