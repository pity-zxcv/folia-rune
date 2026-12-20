use crate::{FoliumQueueVersions,FoliumSongRefPool,find_folium_queue_current_index,resolve_folium_queue_kind};
use folia_core::{is_stage_playback_song,same_playback_key_sequence};
use serde_json::{Value,json};
use std::collections::HashMap;

pub const QUEUE_REPLACE_MIN_INTERVAL_MS:i64=1000;

fn refusal(reason:&str,version:&str,index:Option<usize>,retry_after_ms:Option<i64>)->Value{
    json!({"status":"refused","reason":reason,"version":version,"index":index,"retryAfterMs":retry_after_ms})
}

/// Decision half of hostQueueReplace.replaceFoliumQueue. Store mutation, undo snapshot, persistence,
/// prefetch scheduling and logging are host effects; `write` is the queue to write when one is required.
pub struct FoliumQueueReplaceDecision{pub result:Value,pub write:Option<Vec<Value>>,pub ends_fm:bool}

#[derive(Default)]
pub struct FoliumQueueReplaceLimiter{last_replace_at:HashMap<String,i64>}

impl FoliumQueueReplaceLimiter{
    pub fn decide(
        &mut self,
        state:&Value,
        queue_identity:u64,
        next_queue_identity:u64,
        refs:&[String],
        expected_version:&str,
        mod_id:&str,
        now_ms:i64,
        pool:&FoliumSongRefPool,
        versions:&mut FoliumQueueVersions,
    )->FoliumQueueReplaceDecision{
        let empty=Vec::new();let queue=state.get("playQueue").and_then(Value::as_array).unwrap_or(&empty);
        let kind=resolve_folium_queue_kind(state);
        let version=versions.read(queue,queue_identity,kind);
        if kind=="stage"{return FoliumQueueReplaceDecision{result:refusal("stage",&version,None,None),write:None,ends_fm:false}}
        if state.get("transitionDisplay").is_some_and(|v|!v.is_null()){return FoliumQueueReplaceDecision{result:refusal("transition",&version,None,None),write:None,ends_fm:false}}
        if expected_version!=version{return FoliumQueueReplaceDecision{result:refusal("stale-version",&version,None,None),write:None,ends_fm:false}}
        let mut next=Vec::new();
        for (index,reference) in refs.iter().enumerate(){
            let Some(song)=pool.resolve(reference)else{return FoliumQueueReplaceDecision{result:refusal("stale-ref",&version,Some(index),None),write:None,ends_fm:false}};
            if is_stage_playback_song(song){return FoliumQueueReplaceDecision{result:refusal("not-queueable",&version,Some(index),None),write:None,ends_fm:false}}
            next.push(song.clone());
        }
        let is_fm=state.get("isFmMode").and_then(Value::as_bool).unwrap_or(false);
        if !is_fm&&same_playback_key_sequence(queue,&next){
            let result=json!({"status":"replaced","version":version,"length":queue.len(),"currentIndex":find_folium_queue_current_index(state)});
            return FoliumQueueReplaceDecision{result,write:None,ends_fm:false}
        }
        if let Some(last)=self.last_replace_at.get(mod_id){
            let elapsed=now_ms-*last;
            if elapsed<QUEUE_REPLACE_MIN_INTERVAL_MS{
                return FoliumQueueReplaceDecision{result:refusal("rate-limited",&version,None,Some(QUEUE_REPLACE_MIN_INTERVAL_MS-elapsed)),write:None,ends_fm:false}
            }
        }
        let next_version=versions.record_replace(&next,next_queue_identity,"queue",mod_id);
        self.last_replace_at.insert(mod_id.to_owned(),now_ms);
        let mut after=state.clone();
        if let Some(object)=after.as_object_mut(){
            object.insert("playQueue".into(),Value::Array(next.clone()));
            object.insert("isFmMode".into(),Value::Bool(false));
        }
        let result=json!({"status":"replaced","version":next_version,"length":next.len(),"currentIndex":find_folium_queue_current_index(&after)});
        FoliumQueueReplaceDecision{result,write:Some(next),ends_fm:is_fm}
    }
}
