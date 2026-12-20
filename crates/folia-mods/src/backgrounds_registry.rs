use serde_json::{Map,Value,json};

fn error(message:&str)->Value{json!({"name":"Error","message":message})}

pub fn folium_background_mode(id:&str)->String{format!("mod:{id}")}
pub fn folium_background_settings_scope(id:&str)->String{format!("background:{id}")}
pub fn folium_background_label_key(mode:&str)->String{format!("ui.modBackground.{}",mode.replace(':',"."))}
pub fn resolve_background_label_fallback(label:&Value,id:&str)->String{
    label.get("zh-CN").and_then(Value::as_str).or_else(||label.get("en").and_then(Value::as_str)).unwrap_or(id).into()
}

pub fn validate_background_registration(mount_is_function:bool,settings_panel_present:bool,settings_len:usize)->Result<(),Value>{
    if !mount_is_function{return Err(error("backgrounds.register: mount must be a function"))}
    if settings_panel_present&&settings_len==0{return Err(error("backgrounds.register: settingsPanel needs a settings schema"))}
    Ok(())
}

pub fn project_background_registry_entry(id:&str,stored:&Value)->Value{
    let def=stored.get("def").cloned().unwrap_or(Value::Null);
    let mode=stored.get("mode").and_then(Value::as_str).unwrap_or_default();
    let order=def.get("order").and_then(Value::as_f64).filter(|order|order.is_finite()).unwrap_or(500.0);
    let has_access=stored.get("settingsAccess").is_some_and(|access|!access.is_null());
    let mut out=Map::new();
    out.insert("mode".into(),json!(mode));
    out.insert("order".into(),if order.fract()==0.0{json!(order as i64)}else{json!(order)});
    out.insert("labelKey".into(),json!(folium_background_label_key(mode)));
    out.insert("labelFallback".into(),json!(resolve_background_label_fallback(def.get("label").unwrap_or(&Value::Null),id)));
    out.insert("hasSettingsPanel".into(),json!(has_access));
    out.insert("hasReset".into(),json!(has_access));
    Value::Object(out)
}
