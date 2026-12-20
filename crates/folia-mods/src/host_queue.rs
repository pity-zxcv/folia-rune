use crate::{FoliumSongRefPool,to_folium_song};
use folia_core::get_playback_song_key;
use serde_json::{Value,json};

fn truthy(value:Option<&Value>)->bool{match value{None|Some(Value::Null)=>false,Some(Value::Bool(v))=>*v,Some(Value::String(v))=>!v.is_empty(),Some(Value::Number(v))=>v.as_f64().is_some_and(|v|v!=0.0),Some(_)=>true}}
fn display_song(state:&Value)->Option<&Value>{
    state.get("transitionDisplay").and_then(|display|display.get("song")).filter(|song|!song.is_null()).or_else(||state.get("currentSong")).filter(|song|!song.is_null())
}
fn is_stage_song(song:Option<&Value>)->bool{
    song.is_some_and(|song|song.get("sourceRef").and_then(|r|r.get("kind")).and_then(Value::as_str)==Some("stage")||truthy(song.get("isStage")))
}

/// Stage wins over FM; otherwise the mode flag decides.
pub fn resolve_folium_queue_kind(state:&Value)->&'static str{
    if state.get("activePlaybackContext").and_then(Value::as_str)==Some("stage")||is_stage_song(display_song(state)){"stage"}
    else if truthy(state.get("isFmMode")){"fm"}else{"queue"}
}
pub fn find_folium_queue_current_index(state:&Value)->i64{
    let Some(displayed)=display_song(state)else{return -1};
    let key=get_playback_song_key(displayed);
    state.get("playQueue").and_then(Value::as_array).map(|queue|queue.iter().position(|song|get_playback_song_key(song)==key).map(|x|x as i64).unwrap_or(-1)).unwrap_or(-1)
}

/// One queue page, centered on the displayed song unless an offset was passed. Queue-version minting is host state,
/// supplied as `version` by the already ported queue-version model.
pub fn build_folium_queue_snapshot(state:&Value,offset:Option<i64>,limit:usize,version:&str,pool:&mut FoliumSongRefPool)->Value{
    let empty=Vec::new();let queue=state.get("playQueue").and_then(Value::as_array).unwrap_or(&empty);
    let length=queue.len();let current_index=find_folium_queue_current_index(state);
    let start=match offset{
        None=>if current_index<0{0}else{((current_index.max(0) as usize).saturating_sub(limit/2)).min(length.saturating_sub(limit))},
        Some(offset)=>offset.max(0) as usize,}.min(length);
    let items=queue.iter().skip(start).take(limit).enumerate().map(|(position,song)|json!({"song":to_folium_song(Some(song),pool),"index":start+position})).collect::<Vec<_>>();
    let kind=resolve_folium_queue_kind(state);
    json!({"items":items,"length":length,"currentIndex":current_index,"kind":kind,"version":version})
}

/// Resolve `playQueueItem`; `expected_ref` is resolved by the host's song-ref pool before this pure decision.
pub fn resolve_folium_queue_play_request(state:&Value,index:i64,expected_song:Option<&Value>,expected_ref_supplied:bool)->Value{
    if resolve_folium_queue_kind(state)=="stage"{return Value::Null}
    let empty=Vec::new();let queue=state.get("playQueue").and_then(Value::as_array).unwrap_or(&empty);
    if index<0||index as usize>=queue.len(){return Value::Null}
    let song=&queue[index as usize];
    if expected_ref_supplied{
        let Some(expected)=expected_song else{return Value::Null};
        if get_playback_song_key(expected)!=get_playback_song_key(song){return Value::Null}
    }
    json!({"song":song,"queue":queue,"isFm":truthy(state.get("isFmMode"))})
}
