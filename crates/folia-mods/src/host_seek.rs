use serde_json::Value;

pub const SEEK_JUMP_SEC:f64=1.5;

#[derive(Debug,Clone)]
pub struct FoliumSeekPending{pub position:f64,pub song_key_before:Option<String>}

/// playback.seeked inference state machine from hostBridge. Positions are seconds, times milliseconds.
pub struct FoliumSeekDetectionModel{
    last:f64,
    last_at:f64,
    settled_song_key:Option<String>,
    settle_pending:bool,
    hold_ended_this_tick:bool,
    resync_pending:bool,
}

fn display_song_key(state:&Value)->Option<String>{
    let song=state.pointer("/transitionDisplay/song").unwrap_or(&state["currentSong"]);
    if song.is_null(){None}else{Some(folia_core::get_playback_song_key(song))}
}
fn display_player_state(state:&Value)->&str{
    let raw=state["playerState"].as_str().unwrap_or("IDLE");
    let showing_tail=state.get("transitionDisplay").is_some_and(|value|!value.is_null());
    if raw=="IDLE"&&(showing_tail||state["isLoadingToPlay"].as_bool().unwrap_or(false)){"PLAYING"}else{raw}
}

impl FoliumSeekDetectionModel{
    pub fn new(initial_position:f64,now_ms:f64,state:&Value)->Self{
        Self{last:initial_position,last_at:now_ms,settled_song_key:display_song_key(state),settle_pending:false,hold_ended_this_tick:false,resync_pending:false}
    }

    fn rebase(&mut self,position:f64,now_ms:f64){self.last=position;self.last_at=now_ms}

    /// Playback-store change. Identity arguments are upstream object identity; keys are supplied by the host.
    pub fn playback_store_changed(
        &mut self,
        state:&Value,
        previous:&Value,
        position:f64,
        now_ms:f64,
        song_identity_changed:bool,
        hold_changed:bool,
    ){
        let showing_tail=state.get("transitionDisplay").is_some_and(|value|!value.is_null());
        if hold_changed&&!showing_tail{self.hold_ended_this_tick=true}
        if (song_identity_changed||hold_changed)&&!self.settle_pending{self.settle_pending=true}
        if song_identity_changed||hold_changed||display_player_state(state)!=display_player_state(previous)||state["isLoadingToPlay"]!=previous["isLoadingToPlay"]{
            self.rebase(position,now_ms)
        }
    }

    pub fn flush_settle_microtask(&mut self,state:&Value){
        self.settle_pending=false;
        let song_key=display_song_key(state);
        if self.hold_ended_this_tick&&song_key!=self.settled_song_key{self.resync_pending=true}
        self.hold_ended_this_tick=false;
        self.settled_song_key=song_key;
    }

    /// A clock write. A returned seek must be checked in its own microtask with `flush_seek_microtask`.
    pub fn time_changed(&mut self,value:f64,now_ms:f64,state:&Value)->Option<FoliumSeekPending>{
        let expected=if display_player_state(state)=="PLAYING"&&!state["isLoadingToPlay"].as_bool().unwrap_or(false){self.last+(now_ms-self.last_at)/1000.0}else{self.last};
        self.last=value;self.last_at=now_ms;
        if state.get("transitionDisplay").is_some_and(|display|!display.is_null()){return None}
        if self.resync_pending{self.resync_pending=false;return None}
        if (value-expected).abs()<=SEEK_JUMP_SEC{return None}
        Some(FoliumSeekPending{position:value,song_key_before:self.settled_song_key.clone()})
    }

    /// The delayed seek confirmation: a net displayed-track change inside the tick invalidates it.
    pub fn flush_seek_microtask(&mut self,state:&Value,pending:&FoliumSeekPending)->bool{
        display_song_key(state)==pending.song_key_before
    }
}
