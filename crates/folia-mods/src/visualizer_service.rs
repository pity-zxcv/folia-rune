use serde_json::{Map,Value,json};
use std::collections::HashMap;

pub const FOLIUM_LYRIC_RENDER_SCALES:[f64;5]=[0.5,0.75,1.0,1.5,2.0];
pub const FOLIUM_LYRIC_ANTIALIAS_MODES:[&str;3]=["auto","on","off"];
pub const FOLIUM_ANIMATION_INTENSITIES:[&str;3]=["calm","normal","chaotic"];
pub const FOLIUM_BEAT_EFFECT_STRENGTH_MAX:f64=2.0;
pub const VISUALIZER_WRITE_MIN_INTERVAL_MS:u64=1000;
pub const VISUALIZER_WRITES_PER_MINUTE:usize=20;
pub const VISUALIZER_MINUTE_MS:u64=60_000;

fn invalid(problem:&str)->Value{json!({"name":"TypeError","message":format!("invalid-arguments: {problem}")})}

pub fn validate_render_quality_patch(patch:&Value)->Result<Value,Value>{
    if !patch.is_object(){return Err(invalid("patch must be { scale?, antialias? }"))}
    let mut out=Map::new();
    if let Some(scale)=patch.get("scale"){
        if !scale.as_f64().is_some_and(|scale|FOLIUM_LYRIC_RENDER_SCALES.contains(&scale)){return Err(invalid("scale must be one of 0.5, 0.75, 1, 1.5, 2"))}
        out.insert("scale".into(),scale.clone());
    }
    if let Some(antialias)=patch.get("antialias"){
        if !antialias.as_str().is_some_and(|mode|FOLIUM_LYRIC_ANTIALIAS_MODES.contains(&mode)){return Err(invalid("antialias must be one of auto, on, off"))}
        out.insert("antialias".into(),antialias.clone());
    }
    Ok(Value::Object(out))
}

fn finite(value:&Value,key:&str)->Result<f64,Value>{
    value.as_f64().filter(|value|value.is_finite()).ok_or_else(||invalid(&format!("{key} must be a finite number")))
}
fn clamp(value:f64,min:f64,max:f64)->f64{value.max(min).min(max)}
fn rounded_step(value:f64,min:f64,step:f64,max:f64)->f64{
    let stepped=min+((value-min)/step).round()*step;
    clamp((stepped*10_000_000_000.0).round()/10_000_000_000.0,min,max)
}

/// Fits one tuning value to its declared key. `info` uses the upstream fields type/min/max/step/options.
pub fn fit_tuning_value(key:&str,info:&Value,value:&Value)->Result<Value,Value>{
    match info.get("type").and_then(Value::as_str){
        Some("number")=>{
            let number=finite(value,key)?;
            let min=info.get("min").and_then(Value::as_f64).unwrap_or(0.0);
            let max=info.get("max").and_then(Value::as_f64).unwrap_or(0.0);
            let within=clamp(number,min,max);
            let fitted=match info.get("step"){
                None|Some(Value::Null)=>within,
                Some(step)=>rounded_step(within,min,step.as_f64().unwrap_or(1.0),max),
            };
            Ok(json!(fitted))
        },
        Some("boolean")=>value.as_bool().map(Value::Bool).ok_or_else(||invalid(&format!("{key} must be a boolean"))),
        Some("choice")=>{
            let options=info.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
            if options.iter().any(|option|option==value){Ok(value.clone())}else{
                let names=options.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                Err(invalid(&format!("{key} must be one of {names}")))
            }
        },
        _=>Err(invalid(&format!("{key} cannot be set"))),
    }
}

pub fn validate_tuning_patch(keys:&Value,current:&Value,patch:&Value)->Result<(Value,Vec<String>),Value>{
    if !patch.is_object(){return Err(invalid("patch must be an object of tuning keys"))}
    let mut checked=Map::new();let mut ignored=Vec::new();
    for (key,value) in patch.as_object().unwrap(){
        let Some(info)=keys.get(key)else{ignored.push(key.clone());continue};
        let fitted=if current.get(key)==Some(value){value.clone()}else{fit_tuning_value(key,info,value)?};
        checked.insert(key.clone(),fitted);
    }
    Ok((Value::Object(checked),ignored))
}

fn strength(value:&Value,what:&str)->Result<f64,Value>{Ok(clamp(finite(value,what)?,0.0,FOLIUM_BEAT_EFFECT_STRENGTH_MAX))}

/// Checks `setBeatEffects`; `parts_of` is the host lookup, because which modes offer effects is runtime state.
pub fn validate_beat_effects_patch(patch:&Value,mut parts_of:impl FnMut(&str)->Option<Vec<String>>)->Result<(Value,Vec<String>),Value>{
    if !patch.is_object(){return Err(invalid("patch must be an object of beat effect ids"))}
    let mut checked=Map::new();let mut ignored=Vec::new();
    for (id,change) in patch.as_object().unwrap(){
        let Some(parts)=parts_of(id)else{ignored.push(id.clone());continue};
        if !change.is_object(){return Err(invalid(&format!("{id} must be {{ on?, strength?, parts? }}")))}
        let mut effect=Map::new();
        if let Some(on)=change.get("on"){
            let Some(on)=on.as_bool()else{return Err(invalid(&format!("{id}.on must be a boolean")))};
            effect.insert("on".into(),json!(on));
        }
        if let Some(value)=change.get("strength"){effect.insert("strength".into(),json!(strength(value,&format!("{id}.strength"))?));}
        if let Some(part_strengths)=change.get("parts"){
            if !part_strengths.is_object(){return Err(invalid(&format!("{id}.parts must be an object of part strengths")))}
            let mut checked_parts=Map::new();
            for (part,value) in part_strengths.as_object().unwrap(){
                if !parts.iter().any(|known|known==part){ignored.push(format!("{id}:{part}"));continue}
                checked_parts.insert(part.clone(),json!(strength(value,&format!("{id}.parts.{part}"))?));
            }
            if !checked_parts.is_empty(){effect.insert("parts".into(),Value::Object(checked_parts));}
        }
        checked.insert(id.clone(),Value::Object(effect));
    }
    Ok((Value::Object(checked),ignored))
}

pub fn validate_visualizer_mode_id(id:&str,exists:bool)->Result<(),Value>{
    if exists{Ok(())}else{Err(invalid(&format!("\"{id}\" is not a lyric animation mode")))}
}
pub fn validate_background_id(id:&str,exists:bool)->Result<(),Value>{
    if exists{Ok(())}else{Err(invalid(&format!("\"{id}\" is not a background type")))}
}
pub fn validate_animation_intensity(value:&str)->Result<(),Value>{
    if FOLIUM_ANIMATION_INTENSITIES.contains(&value){Ok(())}else{Err(invalid("the animation intensity must be one of calm, normal, chaotic"))}
}

#[derive(Default)]
pub struct FoliumVisualizerWriteLimits{writes:HashMap<String,Vec<u64>>}
impl FoliumVisualizerWriteLimits{
    pub fn within_allowance(&mut self,key:&str,now:u64)->bool{
        let recent=self.writes.entry(key.into()).or_default();
        recent.retain(|at|now.saturating_sub(*at)<VISUALIZER_MINUTE_MS);
        if recent.last().is_some_and(|last|now.saturating_sub(*last)<VISUALIZER_WRITE_MIN_INTERVAL_MS){return false}
        recent.len()<VISUALIZER_WRITES_PER_MINUTE
    }
    pub fn count_write(&mut self,key:&str,now:u64){self.writes.entry(key.into()).or_default().push(now)}
    pub fn uncount_write(&mut self,key:&str,now:u64){
        if let Some(counted)=self.writes.get_mut(key){
            if let Some(index)=counted.iter().rposition(|at|*at==now){counted.remove(index);}
        }
    }
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub enum VisualizerWriteStatus<T>{Done(T),Stopped,RateLimited}

/// Upstream `write`'s count-before-apply rule. A throwing or unchanged source write is uncounted in `finally`.
pub fn visualizer_write_with<T,E>(
    limits:&mut FoliumVisualizerWriteLimits,
    key:&str,
    now:u64,
    stopped:bool,
    unchanged:bool,
    apply:impl FnOnce()->Result<bool,E>,
    done:impl FnOnce()->T,
)->Result<VisualizerWriteStatus<T>,E>{
    if stopped{return Ok(VisualizerWriteStatus::Stopped)}
    if unchanged{return Ok(VisualizerWriteStatus::Done(done()))}
    if !limits.within_allowance(key,now){return Ok(VisualizerWriteStatus::RateLimited)}
    limits.count_write(key,now);
    match apply(){
        Ok(changed)=>{
            if !changed{limits.uncount_write(key,now)}
            Ok(VisualizerWriteStatus::Done(done()))
        },
        Err(error)=>{
            limits.uncount_write(key,now);
            Err(error)
        },
    }
}
