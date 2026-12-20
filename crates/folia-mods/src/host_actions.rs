use crate::{FoliumSongRefPool,to_folium_song_with_identity};
use folia_core::{OnlineLikeCapabilities,resolve_like_availability};
use serde_json::{Value,json};

fn display_song(state:&Value)->&Value{state.pointer("/transitionDisplay/song").unwrap_or(&state["currentSong"])}
fn display_duration(state:&Value)->f64{
    let value=if state.get("transitionDisplay").is_some_and(|display|!display.is_null()){&state["transitionDisplay"]["duration"]}else{&state["duration"]};
    value.as_f64().filter(|duration|duration.is_finite()).unwrap_or(0.0)
}
fn display_player_state(state:&Value)->&str{
    let raw=state["playerState"].as_str().unwrap_or("IDLE");
    let showing_tail=state.get("transitionDisplay").is_some_and(|value|!value.is_null());
    if raw=="IDLE"&&(showing_tail||state["isLoadingToPlay"].as_bool().unwrap_or(false)){"PLAYING"}else{raw}
}

/// The player bar shuffle-slot rule hostActions uses (`activePlaybackContext === 'stage'` is already resolved by the caller).
pub fn can_shuffle_folium_queue(queue_length:usize,is_fm_mode:bool,is_stage_active:bool)->bool{!is_fm_mode&&!is_stage_active&&queue_length>1}

pub fn folium_can_like(state:&Value,controls_disabled:bool,online:impl Fn(&str)->OnlineLikeCapabilities)->bool{
    let song=display_song(state);
    let song=if song.is_null(){None}else{Some(song)};
    !resolve_like_availability(song,controls_disabled,state["activePlaybackContext"].as_str()==Some("stage"),online)["disabled"].as_bool().unwrap_or(true)
}

/// `getPlaybackState` projection. `position` is the host motion-signal read and `song_identity` its object identity token.
pub fn folium_playback_state_projection(state:&Value,position:f64,is_liked:bool,controls_disabled:bool,song_identity:u64,pool:&mut FoliumSongRefPool,online:impl Fn(&str)->OnlineLikeCapabilities)->Value{
    let song=display_song(state);
    let song_opt=if song.is_null(){None}else{Some(song)};
    let player=display_player_state(state);
    json!({
        "song":to_folium_song_with_identity(song_opt,pool,song_identity),
        "state":if player=="PLAYING"{"playing"}else if player=="PAUSED"{"paused"}else{"stopped"},
        "position":position,
        "duration":display_duration(state),
        "liked":song_opt.is_some()&&is_liked,
        "canLike":folium_can_like(state,controls_disabled,online),
    })
}
