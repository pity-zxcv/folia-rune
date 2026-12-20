use serde_json::{Map,Value,json};

fn error(message:&str)->Value{json!({"name":"Error","message":message})}

pub fn folium_visualizer_mode(id:&str)->String{format!("mod:{id}")}
pub fn folium_visualizer_settings_scope(id:&str)->String{format!("visualizer:{id}")}
pub fn folium_visualizer_label_key(mode:&str)->String{format!("ui.modVisualizer.{}",mode.replace(':',"."))}

/// Upstream fallback order: zh-CN, en, the document language, then the registry id.
pub fn resolve_visualizer_label_fallback(label:&Value,id:&str,document_language:&str)->String{
    label.get("zh-CN").and_then(Value::as_str)
        .or_else(||label.get("en").and_then(Value::as_str))
        .or_else(||label.get(document_language).and_then(Value::as_str))
        .unwrap_or(id).into()
}

/// Function-ness is host input metadata here: JS functions cannot cross serde_json.
pub fn validate_visualizer_registration(mount_is_function:bool,settings_panel_present:bool,settings_panel_is_function:bool,settings_len:usize)->Result<(),Value>{
    if !mount_is_function{return Err(error("visualizers.register: mount must be a function"))}
    if settings_panel_present&&!settings_panel_is_function{return Err(error("visualizers.register: settingsPanel must be a mount function"))}
    if settings_panel_present&&settings_len==0{return Err(error("visualizers.register: settingsPanel needs a settings schema (it decides keys, defaults and validation)"))}
    Ok(())
}

pub fn visualizer_host_layers(def:&Value)->(bool,bool){
    (def.pointer("/hostLayers/background").and_then(Value::as_bool)!=Some(false),def.pointer("/hostLayers/subtitles").and_then(Value::as_bool)!=Some(false))
}

/// The non-renderer projection appended to the host visualizer registry.
pub fn project_visualizer_registry_entry(id:&str,stored:&Value,document_language:&str)->Value{
    let def=stored.get("def").cloned().unwrap_or(Value::Null);
    let mode=stored.get("mode").and_then(Value::as_str).unwrap_or_default();
    let order=def.get("order").and_then(Value::as_f64).filter(|order|order.is_finite()).unwrap_or(500.0);
    let label_fallback=resolve_visualizer_label_fallback(def.get("label").unwrap_or(&Value::Null),id,document_language);
    let host_background=stored.get("hostBackground").and_then(Value::as_bool)!=Some(false);
    let mut out=Map::new();
    out.insert("mode".into(),json!(mode));
    out.insert("order".into(),if order.fract()==0.0{json!(order as i64)}else{json!(order)});
    out.insert("labelKey".into(),json!(folium_visualizer_label_key(mode)));
    out.insert("labelFallback".into(),json!(label_fallback));
    out.insert("previewSeed".into(),json!(mode));
    out.insert("previewStartOffset".into(),json!(0));
    if !host_background{out.insert("background".into(),json!(false));}
    out.insert("hasSettingsPanel".into(),json!(stored.get("settingsAccess").is_some_and(|access|!access.is_null())));
    Value::Object(out)
}
