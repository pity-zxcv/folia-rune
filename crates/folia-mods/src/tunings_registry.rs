use crate::sanitize_folium_params;
use serde_json::{Map,Value,json};
use std::collections::HashMap;

fn error(message:String)->Value{json!({"name":"Error","message":message})}
fn finite(value:Option<&Value>)->Option<f64>{value.and_then(Value::as_f64).filter(|value|value.is_finite())}
fn number(value:f64)->Value{if value.fract()==0.0{json!(value as i64)}else{json!(value)}}

#[derive(Default)]
pub struct FoliumTuningKeyOwners{owners:HashMap<String,HashMap<String,String>>}
impl FoliumTuningKeyOwners{
    pub fn claim_keys(&mut self,target:&str,id:&str,keys:&[String]){
        let owners=self.owners.entry(target.into()).or_default();
        for key in keys{owners.insert(key.clone(),id.into());}
    }
    pub fn release_keys(&mut self,target:&str,id:&str){
        if let Some(owners)=self.owners.get_mut(target){owners.retain(|_,owner|owner!=id)}
    }
    pub fn owner(&self,target:&str,key:&str)->Option<&str>{self.owners.get(target)?.get(key).map(String::as_str)}
}

/// Validates one tuning registration against the target mode's declared numeric tunables and current key owners.
/// The returned settings have ranges intersected and defaults clamped exactly as the upstream registry stores them.
pub fn validate_folium_tuning(
    id:&str,
    target:&str,
    settings_input:&Value,
    tunables:Option<&Value>,
    owners:&FoliumTuningKeyOwners,
    mut report:impl FnMut(&str,&str),
)->Result<Vec<Value>,Value>{
    if tunables.is_none(){return Err(error(format!("tunings.register: \"{target}\" is not a mode with Folium tunables")))}
    let tunables=tunables.unwrap();
    let sanitized=sanitize_folium_params(settings_input,false,|_,_|{});
    let mut settings=Vec::new();
    for param in sanitized{
        let key=param.get("key").and_then(Value::as_str).unwrap_or("");
        let tunable=tunables.get(key);
        if param.get("type").and_then(Value::as_str)!=Some("number")||tunable.is_none(){
            report(&format!("tuning {id}"),&format!("\"{key}\" is not a numeric tunable of {target}"));
            continue;
        }
        let tunable=tunable.unwrap();
        if let Some(owner)=owners.owner(target,key){
            if owner!=id{
                report(&format!("tuning {id}"),&format!("\"{target}.{key}\" is already tuned by {owner}"));
                continue;
            }
        }
        let tunable_min=finite(tunable.get("min")).unwrap_or(0.0);
        let tunable_max=finite(tunable.get("max")).unwrap_or(0.0);
        let min=tunable_min.max(finite(param.get("min")).unwrap_or(tunable_min));
        let max=tunable_max.min(finite(param.get("max")).unwrap_or(tunable_max));
        if min>max{
            report(&format!("tuning {id}"),&format!("\"{key}\" range does not overlap {target}'s [{tunable_min}, {tunable_max}]"));
            continue;
        }
        let identity=finite(tunable.get("identity")).unwrap_or(0.0);
        let requested=finite(param.get("defaultValue")).unwrap_or(identity);
        let mut normalized=param.as_object().cloned().unwrap_or_default();
        normalized.insert("min".into(),number(min));
        normalized.insert("max".into(),number(max));
        normalized.insert("defaultValue".into(),number(max.min(min.max(requested))));
        settings.push(Value::Object(normalized));
    }
    if settings.is_empty(){return Err(error(format!("tunings.register: no usable tunable keys for \"{target}\"")))}
    Ok(settings)
}

/// `readFoliumTunings`: every numeric value of the registrations targeting one mode, in registration order.
pub fn merge_folium_tunings(entries:&[Value],target:&str,values:impl Fn(&Value)->Value)->Value{
    let mut merged=Map::new();
    for entry in entries{
        if entry.pointer("/def/target").and_then(Value::as_str)!=Some(target){continue}
        let got=values(&entry["def"]);
        let Some(settings)=entry.pointer("/def/settings").and_then(Value::as_array)else{continue};
        for param in settings{
            let Some(key)=param.get("key").and_then(Value::as_str)else{continue};
            if let Some(value)=got.get(key).filter(|value|value.is_number()){merged.insert(key.into(),value.clone());}
        }
    }
    Value::Object(merged)
}
