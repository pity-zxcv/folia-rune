use crate::{PersonalFmCatalog,PersonalFmSelection,personal_fm_entry_label};
use serde_json::{Value,json};

pub const MODE_ID_PREFIX:&str="fm-mode-pick-";
pub const SCENE_ID_PREFIX:&str="fm-scene-pick-";

pub fn read_personal_fm_option(command_id:&str)->Value{
    if let Some(id)=command_id.strip_prefix(MODE_ID_PREFIX){json!({"kind":"mode","id":id})}
    else if let Some(id)=command_id.strip_prefix(SCENE_ID_PREFIX){json!({"kind":"scene","id":id})}
    else{Value::Null}
}
fn normalize(value:&str)->String{value.trim().to_lowercase().chars().filter(|ch|!matches!(ch,' '|'_'|'-')).collect()}

#[derive(Clone)]struct OptionRow{id:String,label:String,match_id:String,keywords:Vec<String>,selection:PersonalFmSelection}
fn build_options(catalog:&PersonalFmCatalog,current:&PersonalFmSelection,translate:impl Fn(&str,Option<&str>)->String)->Vec<OptionRow>{
    let mut rows=Vec::new();
    for entry in &catalog.modes{
        rows.push(OptionRow{
            id:format!("{MODE_ID_PREFIX}{}",entry.id),label:personal_fm_entry_label(&entry.label_key,&entry.label_fallback,&translate),match_id:entry.id.clone(),keywords:entry.keywords.clone(),
            selection:if entry.id=="SCENE_RCMD"{PersonalFmSelection{mode:"SCENE_RCMD".into(),scene:current.scene.clone().or_else(||catalog.scenes.first().map(|scene|scene.id.clone()))}}else{PersonalFmSelection{mode:entry.id.clone(),scene:None}},
        })
    }
    for entry in &catalog.scenes{
        rows.push(OptionRow{id:format!("{SCENE_ID_PREFIX}{}",entry.id),label:personal_fm_entry_label(&entry.label_key,&entry.label_fallback,&translate),match_id:entry.id.clone(),keywords:entry.keywords.clone(),selection:PersonalFmSelection{mode:"SCENE_RCMD".into(),scene:Some(entry.id.clone())}})
    }
    rows
}

/// Palette match rows `(command id,title,score,input)` in upstream ranking.
pub fn build_personal_fm_matches(catalog:&PersonalFmCatalog,current:&PersonalFmSelection,query:&str,translate:impl Fn(&str,Option<&str>)->String)->Vec<Value>{
    let normalized=normalize(query);let mut out=Vec::new();
    for (index,option) in build_options(catalog,current,&translate).into_iter().enumerate(){
        let score=if normalized.is_empty(){Some(1000-index as i64)}else{
            [option.label.clone(),option.match_id.clone()].into_iter().chain(option.keywords.clone()).map(|haystack|normalize(&haystack)).filter_map(|haystack|haystack.find(&normalized)).min().map(|best|1000-best as i64)
        };
        if let Some(score)=score{out.push(json!({"id":option.id,"title":option.label,"score":score,"input":""}))}
    }
    out
}

pub fn build_personal_fm_sections(command_ids:&[&str],catalog:&PersonalFmCatalog)->Vec<Value>{
    use std::collections::HashMap;
    let mut by_key:HashMap<String,Vec<usize>>=HashMap::new();
    for (index,id) in command_ids.iter().enumerate(){
        let option=read_personal_fm_option(id);
        let key=match option.get("kind").and_then(Value::as_str){
            Some("mode")=>Some("mode".to_string()),
            Some("scene")=>option.get("id").and_then(Value::as_str).and_then(|id|catalog.scenes.iter().find(|entry|entry.id==id)).map(|entry|entry.category.clone()),
            _=>None,
        };
        if let Some(key)=key{by_key.entry(key).or_default().push(index)}
    }
    let mut sections=Vec::new();
    let mut order=vec![("mode".to_string(),"personalFmMode.category.mode".to_string(),"Mode".to_string())];
    order.extend(catalog.categories.iter().map(|category|(category.id.clone(),category.label_key.clone(),category.label_fallback.clone())));
    for (key,label_key,label_fallback) in order{
        if let Some(indices)=by_key.get(&key){sections.push(json!({"key":key,"labelKey":label_key,"labelFallback":label_fallback,"indices":indices}))}
    }
    sections
}
