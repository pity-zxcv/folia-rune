use crate::folium_params::{filter_folium_param_patch,is_folium_secret_param,merge_folium_param_values};
use serde_json::{Map,Value,json};
use std::collections::{HashMap,HashSet};

pub fn normalize_folium_params_payload(raw:&Value)->Value{
    let Some(object)=raw.as_object() else{return json!({})};
    Value::Object(object.iter().filter(|(_,value)|value.is_object()).map(|(key,value)|(key.clone(),value.clone())).collect())
}

/// Memory/lifetime semantics of the param store; localStorage, timers, zustand identity, and subscriptions are host boundaries.
pub struct FoliumParamStore{
    by_scope:Value,
    secret_keys:HashMap<String,HashSet<String>>,
}
impl Default for FoliumParamStore{fn default()->Self{Self::new()}}
impl FoliumParamStore{
    pub fn new()->Self{Self{by_scope:json!({}),secret_keys:HashMap::new()}}
    pub fn snapshot(&self)->&Value{&self.by_scope}
    fn without_secret_values(&self,scope:&str,values:&Value)->Value{
        let Some(keys)=self.secret_keys.get(scope) else{return values.clone()};
        let Some(object)=values.as_object() else{return values.clone()};
        if !object.keys().any(|key|keys.contains(key)){return values.clone()}
        Value::Object(object.iter().filter(|(key,_)|!keys.contains(*key)).map(|(key,value)|(key.clone(),value.clone())).collect())
    }
    fn without_secrets(&self,by_scope:&Value)->Value{
        if self.secret_keys.is_empty(){return by_scope.clone()}
        let Some(object)=by_scope.as_object()else{return by_scope.clone()};
        let mut out=Map::new();let mut changed=false;
        for (scope,values) in object{
            let kept=self.without_secret_values(scope,values);
            if &kept!=values{changed=true}
            out.insert(scope.clone(),kept);
        }
        if changed{Value::Object(out)}else{by_scope.clone()}
    }
    pub fn replace_all(&mut self,raw:&Value){
        self.by_scope=self.without_secrets(&normalize_folium_params_payload(raw));
    }
    pub fn set_values(&mut self,scope:&str,patch:&Value){
        let filtered=self.without_secret_values(scope,patch);
        let mut root=self.by_scope.as_object().cloned().unwrap_or_default();
        let mut existing=root.get(scope).and_then(Value::as_object).cloned().unwrap_or_default();
        if let Some(patch_object)=filtered.as_object(){for(key,value)in patch_object{existing.insert(key.clone(),value.clone());}}
        root.insert(scope.into(),Value::Object(existing));
        self.by_scope=Value::Object(root);
    }
    pub fn reset_scope(&mut self,scope:&str){
        if let Some(mut root)=self.by_scope.as_object().cloned(){root.remove(scope);self.by_scope=Value::Object(root)}
    }
    pub fn exclude_secret_keys(&mut self,scope:&str,keys:&[String]){
        if keys.is_empty(){return}
        let entry=self.secret_keys.entry(scope.into()).or_default();
        for key in keys{entry.insert(key.clone());}
        if let Some(stored)=self.by_scope.get(scope).cloned(){
            let kept=self.without_secret_values(scope,&stored);
            if kept!=stored{if let Some(mut root)=self.by_scope.as_object().cloned(){root.insert(scope.into(),kept);self.by_scope=Value::Object(root)}}
        }
    }
    /// Deterministic access projection for one schema/scope.
    pub fn access_get(&mut self,scope:&str,schema:&[Value])->Value{
        let keys=schema.iter().filter(|param|is_folium_secret_param(param)).filter_map(|param|param.get("key").and_then(Value::as_str).map(str::to_string)).collect::<Vec<_>>();
        self.exclude_secret_keys(scope,&keys);
        merge_folium_param_values(schema,self.by_scope.get(scope))
    }
    pub fn access_set(&mut self,scope:&str,schema:&[Value],patch:&Value){
        let filtered=filter_folium_param_patch(schema,patch);
        if filtered.as_object().is_some_and(|object|!object.is_empty()){self.set_values(scope,&filtered)}
    }
}
