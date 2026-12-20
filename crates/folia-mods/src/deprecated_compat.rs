use regex::Regex;
use serde_json::{Map,Value,json};
use std::sync::LazyLock;

static OLD_MOUNT:LazyLock<Regex>=LazyLock::new(||Regex::new(r#"(data-folium-kind\s*[~|^$*]?=\s*["']?)control-button\b"#).unwrap());

pub fn rename_old_mount_name(text:&str)->(String,bool){
    let renamed=OLD_MOUNT.replace_all(text,"${1}progress-button").to_string();
    let found=renamed!=text;
    (renamed,found)
}

/// Ponder target rewrite: only `hoverSelector` and `selector` string fields are selector text.
pub fn rename_old_mount_in(value:&Value,key:Option<&str>)->(Value,bool){
    let mut found=false;
    let out=match value{
        Value::String(text)=>{
            if matches!(key,Some("hoverSelector")|Some("selector")){
                let (renamed,did)=rename_old_mount_name(text);found=did;json!(renamed)
            }else{value.clone()}
        },
        Value::Array(items)=>{
            let mut next=Vec::new();
            for item in items{let (changed,did)=rename_old_mount_in(item,None);found|=did;next.push(changed)}
            Value::Array(next)
        },
        Value::Object(object)=>{
            let mut next=Map::new();
            for (name,item) in object{let (changed,did)=rename_old_mount_in(item,Some(name));found|=did;next.insert(name.clone(),changed);}
            Value::Object(next)
        },
        _=>value.clone(),
    };
    (out,found)
}

/// Definition compatibility: a tuning's old `params` becomes `settings` when no new key exists;
/// style CSS gets the progress-button container name. Mount wrapping itself is a host callback boundary.
pub fn with_old_definition_names(kind:&str,def:&Value)->(Value,Vec<&'static str>){
    if !def.is_object(){return (def.clone(),vec![])}
    let mut object=def.as_object().unwrap().clone();let mut warnings=Vec::new();
    if kind=="tunings"&&object.contains_key("params")&&!object.contains_key("settings"){
        warnings.push("tuning-params");
        if let Some(params)=object.remove("params"){object.insert("settings".into(),params);}
    }
    if kind=="styles"{
        if let Some(css)=object.get("css").and_then(Value::as_str){
            let (renamed,found)=rename_old_mount_name(css);
            if found{warnings.push("control-button-mount");object.insert("css".into(),json!(renamed));}
        }
    }
    (Value::Object(object),warnings)
}

pub fn deprecated_unknown_event_is_inert()->bool{true}
pub fn internals_no_folia_error()->Value{json!({"name":"Error","message":"internals-require-folia-range (pin host versions with \"folia\" in mod.json)"})}
pub fn internals_unavailable_error(context:&str)->Value{json!({"name":"Error","message":format!("internals-unavailable-in-{context}-context")})}
