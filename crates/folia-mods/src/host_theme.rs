//! Folium theme-override projection and task event batching from `runtime/theme/hostTheme.ts`.

use serde_json::Value;

fn projection(override_mod_id:Option<&str>,custom_preferred:bool)->Value{
    serde_json::json!({"modId":override_mod_id,"writable":!custom_preferred})
}

fn signature(override_mod_id:Option<&str>,custom_preferred:bool)->String{
    serde_json::to_string(&projection(override_mod_id,custom_preferred)).unwrap()
}

/// `buildFoliumThemeOverride`: the same object while the pair it reports is unchanged. Rust cannot
/// hand out JS object identity, so callers observe `revision` changing exactly where identity would.
#[derive(Default)]
pub struct FoliumThemeOverrideProjection{
    cached_signature:Option<String>,
    pub revision:u64,
}

impl FoliumThemeOverrideProjection{
    pub fn read(&mut self,override_mod_id:Option<&str>,custom_preferred:bool)->Value{
        let next=signature(override_mod_id,custom_preferred);
        if self.cached_signature.as_deref()!=Some(next.as_str()){
            self.cached_signature=Some(next);
            self.revision+=1;
        }
        projection(override_mod_id,custom_preferred)
    }
    pub fn prime(&mut self,override_mod_id:Option<&str>,custom_preferred:bool)->String{
        let key=signature(override_mod_id,custom_preferred);
        self.cached_signature=Some(key.clone());
        key
    }
}

/// `theme.overrideChanged`: all changes of one task become at most one event, carrying the settled
/// override and the last non-host origin of that task.
pub struct FoliumThemeOverrideEvents{
    last_signature:String,
    pending_origins:Vec<Value>,
}

impl FoliumThemeOverrideEvents{
    pub fn new(initial_override_mod_id:Option<&str>,custom_preferred:bool)->Self{
        Self{last_signature:signature(initial_override_mod_id,custom_preferred),pending_origins:Vec::new()}
    }
    /// The store subscription's change gate. Override identity is host-observed because upstream
    /// compares object identity, not JSON equality.
    pub fn store_changed(&mut self,override_identity_changed:bool,custom_preferred_changed:bool,origin:Value)->bool{
        if override_identity_changed{self.note_change(origin);true}else if custom_preferred_changed{self.note_change(serde_json::json!({"kind":"host"}));true}else{false}
    }
    pub fn note_change(&mut self,origin:Value){
        self.pending_origins.push(origin);
    }
    pub fn flush(&mut self,override_mod_id:Option<&str>,custom_preferred:bool,has_handlers:bool)->Option<Value>{
        let origins=std::mem::take(&mut self.pending_origins);
        if origins.is_empty(){return None}
        let visible=projection(override_mod_id,custom_preferred);
        let visible_signature=serde_json::to_string(&visible).unwrap();
        if visible_signature==self.last_signature{return None}
        self.last_signature=visible_signature;
        if !has_handlers{return None}
        let last=origins.iter().rev().find(|origin|origin["kind"]!="host").cloned().unwrap_or_else(||serde_json::json!({"kind":"host"}));
        let origin=serde_json::json!({"kind":last["kind"],"modId":if last["kind"]=="mod"{last.get("modId").cloned().unwrap_or(Value::Null)}else{Value::Null}});
        Some(serde_json::json!({"override":visible,"origin":origin}))
    }
}

/// A mod counts as running only when installed, enabled and not skipped in this run.
pub fn folium_mod_enabled_in_list(list:&[Value],mod_id:&str)->bool{
    list.iter().any(|entry|entry["id"]==mod_id&&entry["enabled"].as_bool().unwrap_or(false)&&entry["status"]!="skipped")
}
