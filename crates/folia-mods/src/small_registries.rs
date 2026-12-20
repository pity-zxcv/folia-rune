use serde_json::{Value,json};

fn error(message:&str)->Value{json!({"name":"Error","message":message})}

pub const FOLIUM_STAGE_SLOTS:[&str;3]=["player.stage.back","player.stage.front","app.overlay"];

pub fn validate_settings_section_registration(valid_settings_len:usize,settings_panel_present:bool,settings_panel_is_function:bool)->Result<(),Value>{
    if valid_settings_len==0{return Err(error("settingsSections.register: settings must declare at least one valid field"))}
    if settings_panel_present&&!settings_panel_is_function{return Err(error("settingsSections.register: settingsPanel must be a mount function"))}
    Ok(())
}

pub fn settings_section_scope(id:&str)->String{format!("settings:{id}")}
pub fn settings_section_secret_keys(settings:&[Value])->Vec<String>{
    settings.iter().filter(|param|param.get("type").and_then(Value::as_str)==Some("secret"))
        .filter_map(|param|param.get("key").and_then(Value::as_str).map(str::to_string)).collect()
}

pub fn validate_stage_layer(slot:&str,mount_is_function:bool)->Result<(),Value>{
    if !FOLIUM_STAGE_SLOTS.contains(&slot){return Err(error(&format!("stageLayers.register: slot must be one of {}",FOLIUM_STAGE_SLOTS.join(", "))))}
    if !mount_is_function{return Err(error("stageLayers.register: mount must be a function"))}
    Ok(())
}

pub const FOLIUM_PANEL_TAB_PREFIX:&str="folium:";
pub const PROGRESS_BUTTON_SLOTS:[&str;2]=["progress.leading","progress.trailing"];

pub fn folium_panel_tab_id(id:&str)->String{format!("{FOLIUM_PANEL_TAB_PREFIX}{id}")}
pub fn validate_player_panel_tab(mount_is_function:bool)->Result<(),Value>{
    if !mount_is_function{return Err(error("playerPanelTabs.register: mount must be a function"))}
    Ok(())
}
pub fn validate_progress_button(slot:&str,mount_is_function:bool,hide_when_collapsed:Option<bool>,hide_present_nonbool:bool)->Result<(),Value>{
    if !PROGRESS_BUTTON_SLOTS.contains(&slot){return Err(error(&format!("progressButtons.register: slot must be one of {}",PROGRESS_BUTTON_SLOTS.join(", "))))}
    if !mount_is_function{return Err(error("progressButtons.register: mount must be a function"))}
    if hide_present_nonbool{return Err(error("progressButtons.register: hideWhenCollapsed must be a boolean"))}
    let _=hide_when_collapsed;
    Ok(())
}
pub fn validate_progress_layer(mount_is_function:bool)->Result<(),Value>{
    if !mount_is_function{return Err(error("progressLayers.register: mount must be a function"))}
    Ok(())
}
pub fn valid_folium_lucide_icon_name(name:&str)->bool{
    !name.is_empty()&&name.split('-').all(|part|!part.is_empty()&&part.bytes().all(|byte|byte.is_ascii_lowercase()||byte.is_ascii_digit()))
}

/// `timeToRatio`: nonpositive duration and nonfinite input clamp to zero before use.
pub fn progress_time_to_ratio(seconds:f64,duration:f64)->f64{
    if !(duration>0.0)||!seconds.is_finite(){return 0.0}
    (seconds/duration).clamp(0.0,1.0)
}
/// The seek target passed onward; `None` is the upstream no-op (nonfinite or disabled).
pub fn progress_seek_target(seconds:f64,duration:f64,disabled:bool)->Option<f64>{
    if !seconds.is_finite()||disabled{return None}
    Some(if duration>0.0{seconds.clamp(0.0,duration)}else{seconds.max(0.0)})
}
/// Registry row ordering: order defaults to 500, then id lexicographically.
pub fn progress_order_key(entry:&Value)->(f64,String){
    (entry.pointer("/def/order").and_then(Value::as_f64).unwrap_or(500.0),entry.get("id").and_then(Value::as_str).unwrap_or_default().to_string())
}
