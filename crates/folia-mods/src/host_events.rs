use crate::{FoliumQueueVersions,FoliumSongRefPool,find_folium_queue_current_index,resolve_folium_queue_kind,to_folium_lines,to_folium_song_with_identity};
use folia_core::get_playback_song_key;
use serde_json::{Value,json};

fn display_song(state:&Value)->&Value{
    state.pointer("/transitionDisplay/song").unwrap_or(&state["currentSong"])
}
fn display_lyrics(state:&Value)->&Value{
    if state.get("transitionDisplay").is_some_and(|value|!value.is_null()){&state["transitionDisplay"]["lyrics"]}else{&state["lyrics"]}
}
fn display_player_state(state:&Value)->&str{
    let raw=state["playerState"].as_str().unwrap_or("IDLE");
    let showing_tail=state.get("transitionDisplay").is_some_and(|value|!value.is_null());
    if raw=="IDLE"&&(showing_tail||state["isLoadingToPlay"].as_bool().unwrap_or(false)){"PLAYING"}else{raw}
}
fn folium_playback_state(state:&str)->&'static str{if state=="PLAYING"{"playing"}else if state=="PAUSED"{"paused"}else{"stopped"}}
fn song_key(song:&Value)->Option<String>{if song.is_null(){None}else{Some(get_playback_song_key(song))}}
fn clamp_media_volume(volume:f64)->f64{volume.max(0.0).min(1.0)}

/// Synchronous decision core of the Folium host-event wiring. Object/array identities and microtask flushing are host-supplied;
/// store subscription and event-bus delivery are host effects.
pub struct FoliumHostEventsModel{
    pub pool:FoliumSongRefPool,
    pub versions:FoliumQueueVersions,
    queue_change_pending:bool,
    writing_refresh:bool,
    pub events:Vec<Value>,
}
impl FoliumHostEventsModel{
    pub fn new(session:&str)->Self{Self{pool:FoliumSongRefPool::default(),versions:FoliumQueueVersions::new(session),queue_change_pending:false,writing_refresh:false,events:Vec::new()}}

    fn queue_outline_changed(state:&Value,previous:&Value,queue_identity:u64,previous_queue_identity:u64,song_identity:Option<u64>,previous_song_identity:Option<u64>)->bool{
        if queue_identity!=previous_queue_identity
            ||state["isFmMode"]!=previous["isFmMode"]
            ||state["activePlaybackContext"]!=previous["activePlaybackContext"]
            ||(!previous["transitionDisplay"].is_null()&&state["transitionDisplay"].is_null()){return true}
        let song=display_song(state);let before=display_song(previous);
        song_identity!=previous_song_identity&&song_key(song)!=song_key(before)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn playback_store_changed(&mut self,state:&Value,previous:&Value,song_identity:Option<u64>,previous_song_identity:Option<u64>,lyrics_identity:Option<u64>,previous_lyrics_identity:Option<u64>,queue_identity:u64,previous_queue_identity:u64,queue_listeners:bool){
        let song=display_song(state).clone();
        if song_identity!=previous_song_identity{
            let dto=to_folium_song_with_identity(Some(&song),&mut self.pool,song_identity.unwrap_or(0));
            self.events.push(json!({"type":"playback.songChanged","event":{"song":dto}}));
        }
        let player=display_player_state(state);let before=display_player_state(previous);
        if player!=before{self.events.push(json!({"type":"playback.stateChanged","event":{"state":folium_playback_state(player)}}))}
        if lyrics_identity!=previous_lyrics_identity&&!self.writing_refresh{
            let lines=to_folium_lines(display_lyrics(state).get("lines"));
            let dto=to_folium_song_with_identity(Some(&song),&mut self.pool,song_identity.unwrap_or(0));
            self.events.push(json!({"type":"lyrics.loaded","event":{"song":dto,"lines":lines}}));
        }
        if !self.queue_change_pending&&queue_listeners&&Self::queue_outline_changed(state,previous,queue_identity,previous_queue_identity,song_identity,previous_song_identity){
            self.queue_change_pending=true;
        }
    }

    /// The queued playback.queueChanged microtask. Upstream reads the settled current state, not the state that scheduled it.
    pub fn flush_queue_changed(&mut self,state:&Value,queue_identity:u64){
        if !self.queue_change_pending{return}
        self.queue_change_pending=false;
        let kind=resolve_folium_queue_kind(state);
        let taken=self.versions.take_change(state["playQueue"].as_array().map(Vec::as_slice).unwrap_or(&[]),queue_identity,kind);
        let event=json!({"length":state["playQueue"].as_array().map_or(0,Vec::len),"currentIndex":find_folium_queue_current_index(state),"version":taken["version"],"byThisMod":false});
        self.events.push(json!({"type":"playback.queueChanged","event":event}));
    }

    pub fn audio_settings_changed(&mut self,state:&Value,previous:&Value){
        if state["volume"]!=previous["volume"]||state["isMuted"]!=previous["isMuted"]{
            self.events.push(json!({"type":"playback.volumeChanged","event":{"volume":clamp_media_volume(state["volume"].as_f64().unwrap_or(0.0)),"muted":state["isMuted"].as_bool().unwrap_or(false)}}));
        }
        if state["loopMode"]!=previous["loopMode"]{self.events.push(json!({"type":"playback.loopModeChanged","event":{"mode":state["loopMode"]}}))}
    }

    pub fn app_view_changed(&mut self,state:&Value,previous:&Value){
        if state["view"]!=previous["view"]{self.events.push(json!({"type":"app.viewChanged","event":{"view":state["view"].as_str().unwrap_or("")}}))}
    }

    pub fn begin_refreshed_lyrics_write(&mut self){self.writing_refresh=true}
    pub fn end_refreshed_lyrics_write(&mut self){self.writing_refresh=false}
}
