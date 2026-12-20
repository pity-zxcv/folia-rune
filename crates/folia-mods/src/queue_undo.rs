use folia_core::get_playback_song_key;
use serde_json::Value;

pub const PROMPT_AGAIN_AFTER_MS:i64=30_000;

#[derive(Clone,Debug,PartialEq)]
pub struct FoliumQueueUndoSnapshot{pub queue:Vec<Value>,pub is_fm_mode:bool,pub displayed_key:Option<String>,pub after_version:String,pub mod_id:String,pub prompted_at:i64}

#[derive(Default)]
pub struct FoliumQueueUndo{snapshot:Option<FoliumQueueUndoSnapshot>}

pub struct FoliumQueueUndoDecision{pub undone:bool,pub write:Option<(Vec<Value>,bool)>}

fn displayed_key(state:&Value)->Option<String>{
    state.get("transitionDisplay").and_then(|display|display.get("song")).filter(|song|!song.is_null()).or_else(||state.get("currentSong")).filter(|song|!song.is_null()).map(get_playback_song_key)
}

impl FoliumQueueUndo{
    /// Keeps the pre-replacement queue. Returns whether the replacement notice is to be shown.
    pub fn hold(&mut self,state:&Value,version_before:&str,after_version:&str,mod_id:&str,now_ms:i64)->bool{
        if let Some(existing)=self.snapshot.as_ref().filter(|existing|existing.after_version==version_before){
            let prompt=existing.mod_id!=mod_id&&now_ms-existing.prompted_at>=PROMPT_AGAIN_AFTER_MS;
            self.snapshot=Some(FoliumQueueUndoSnapshot{after_version:after_version.to_owned(),mod_id:mod_id.to_owned(),prompted_at:if prompt{now_ms}else{existing.prompted_at},..existing.clone()});
            return prompt
        }
        self.snapshot=Some(FoliumQueueUndoSnapshot{
            queue:state.get("playQueue").and_then(Value::as_array).cloned().unwrap_or_default(),
            is_fm_mode:state.get("isFmMode").and_then(Value::as_bool).unwrap_or(false),
            displayed_key:displayed_key(state),
            after_version:after_version.to_owned(),
            mod_id:mod_id.to_owned(),
            prompted_at:now_ms,
        });
        true
    }
    pub fn held_mod(&self)->Option<&str>{self.snapshot.as_ref().map(|snapshot|snapshot.mod_id.as_str())}
    pub fn drop(&mut self){self.snapshot=None}
    /// Decides an undo. `current_version` is read by the host's queue-version owner.
    pub fn undo(&mut self,state:&Value,current_version:&str)->FoliumQueueUndoDecision{
        let Some(held)=self.snapshot.clone()else{return FoliumQueueUndoDecision{undone:false,write:None}};
        self.drop();
        if current_version!=held.after_version{return FoliumQueueUndoDecision{undone:false,write:None}}
        let current_key=state.get("currentSong").filter(|song|!song.is_null()).map(get_playback_song_key);
        let is_fm=held.is_fm_mode&&displayed_key(state)==held.displayed_key&&current_key==held.displayed_key;
        FoliumQueueUndoDecision{undone:true,write:Some((held.queue,is_fm))}
    }
}
