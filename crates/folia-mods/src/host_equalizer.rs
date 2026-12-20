use folia_core::SOUND_PRESETS;
use serde_json::Value;

/// Whether playback currently goes through the host's audio element (and therefore its equalizer).
pub fn folium_host_plays_audio_now(playback_state:&Value)->bool{
    !(playback_state["activePlaybackContext"].as_str()==Some("stage")&&playback_state.get("audioSrc").map_or(true,Value::is_null))
        &&playback_state["playbackRoute"].as_str()!=Some("external")
}

/// A mode id the host can apply, after Folium 1.x retired-id compatibility (currently none retired).
pub fn folium_equalizer_host_mode_id(kind:&str,id:&str)->Option<String>{
    match kind{
        "preset"=>SOUND_PRESETS.iter().any(|preset|preset.id==id).then(||id.to_owned()),
        "custom"=>matches!(id,"custom1"|"custom2").then(||id.to_owned()),
        _=>None,
    }
}
pub fn folium_equalizer_host_has_mode(kind:&str,id:&str)->bool{folium_equalizer_host_mode_id(kind,id).is_some()}

/// The mod-list decision behind curve suspension. `None` means no change yet (no curve or no first list).
pub fn folium_equalizer_curve_suspension(curve_mod_id:Option<&str>,mod_list:Option<&[Value]>)->Option<bool>{
    let mod_id=curve_mod_id?;
    let list=mod_list?;
    Some(!list.iter().any(|entry|entry.get("id").and_then(Value::as_str)==Some(mod_id)&&entry.get("enabled").and_then(Value::as_bool)==Some(true)&&entry.get("status").and_then(Value::as_str)!=Some("skipped")))
}
