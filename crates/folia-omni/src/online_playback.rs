//! Small playback metadata decisions from `services/onlinePlayback.ts`.

use serde_json::Value;

/// `applyOnlineAudioSourceMetadata`: a provided source replayGain shallow-overrides fields of the
/// song's existing one, and only then yields another object. With no source replayGain upstream
/// returns the same object; the JSON projection is unchanged either way.
pub fn apply_online_audio_source_metadata(song:&Value,replay_gain:Option<&Value>)->Value{
    let Some(replay_gain)=replay_gain else{return song.clone()};
    let mut out=song.clone();
    let mut merged=song.get("replayGain").cloned().unwrap_or_else(||serde_json::json!({}));
    if let (Some(target),Some(source))=(merged.as_object_mut(),replay_gain.as_object()){
        for(key,value)in source{target.insert(key.clone(),value.clone());}
    }
    out["replayGain"]=merged;
    out
}
