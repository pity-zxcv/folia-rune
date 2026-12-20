use folia_core::{get_playback_song_key,is_local_playback_song,is_navidrome_playback_song,is_stage_playback_song};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

/// Origin+path recovery identity; stream tokens in the query do not count as another file.
pub fn online_recovery_key(src:Option<&str>)->Option<String>{
    let src=src?;
    let Ok(mut parsed)=Url::parse(src)else{return Some(src.to_string())};
    if parsed.scheme()=="folia-mod"{
        let pairs=parsed.query_pairs().filter(|(name,_)|name!="once").map(|(name,value)|(name.into_owned(),value.into_owned())).collect::<Vec<_>>();
        if pairs.is_empty(){parsed.set_query(None)}else{parsed.query_pairs_mut().clear().extend_pairs(pairs.iter().map(|(name,value)|(name.as_str(),value.as_str())));}
        return Some(parsed.to_string())
    }
    if parsed.scheme()!="http"&&parsed.scheme()!="https"{return Some(src.to_string())}
    Some(format!("{}{}",parsed.origin().ascii_serialization(),parsed.path()))
}

pub fn should_refresh_online_audio_source(current_song:Option<&Value>,audio_src:Option<&str>,fetched_at:Option<u64>,now:u64,ttl_ms:u64,refresh_buffer_ms:u64)->bool{
    let Some(song)=current_song else{return false};
    if is_local_playback_song(song)||is_navidrome_playback_song(song)||is_stage_playback_song(song){return false}
    if audio_src.is_none_or(|src|src.starts_with("blob:")){return false}
    let Some(fetched)=fetched_at else{return false};
    now.saturating_sub(fetched)>=ttl_ms.saturating_sub(refresh_buffer_ms)
}

fn first_truthy_src(values:[Option<&str>;3])->Option<&str>{
    values.into_iter().flatten().find(|value|!value.is_empty())
}

#[derive(Debug,Clone,PartialEq,Eq)]
pub enum OnlineRecoveryBegin{
    NotRecoverable,
    AlreadyAttempted,
    InFlight{recovery_key:String},
    Start{recovery_key:String,normalized_source:Option<String>},
}

/// Synchronous gate inside upstream `recoverOnlinePlaybackSource`: recovery-key normalization,
/// repeat refusal, per-song-start dedupe and the last-failed-source marker. The asynchronous audio
/// load/store effects remain host injected, but they can now share one exact concurrency protocol.
#[derive(Default)]
pub struct OnlineRecoveryGate{
    last_audio_recovery_source:Option<String>,
    in_flight:HashSet<String>,
}

impl OnlineRecoveryGate{
    pub fn new()->Self{Self::default()}

    /// Begin a recovery for one playback start. `start` is the host's `startOfAskedSong` value.
    /// Source fallbacks use JavaScript truthiness: an empty string falls through exactly as upstream.
    pub fn begin(
        &mut self,
        song:Option<&Value>,
        audio_element_present:bool,
        failed_src:Option<&str>,
        audio_current_src:Option<&str>,
        audio_src:Option<&str>,
        start:u64,
        force:bool,
    )->OnlineRecoveryBegin{
        let Some(song)=song else{return OnlineRecoveryBegin::NotRecoverable};
        if !audio_element_present||is_local_playback_song(song)||is_navidrome_playback_song(song)||is_stage_playback_song(song){
            return OnlineRecoveryBegin::NotRecoverable
        }
        let normalized_source=first_truthy_src([failed_src,audio_current_src,audio_src]).and_then(|source|online_recovery_key(Some(source)));
        if !force&&normalized_source.as_ref().is_some_and(|source|self.last_audio_recovery_source.as_ref()==Some(source)){
            return OnlineRecoveryBegin::AlreadyAttempted
        }
        let recovery_key=format!("{}#{start}",get_playback_song_key(song));
        if self.in_flight.contains(&recovery_key){return OnlineRecoveryBegin::InFlight{recovery_key}}
        if let Some(source)=normalized_source.clone(){self.last_audio_recovery_source=Some(source)}
        self.in_flight.insert(recovery_key.clone());
        OnlineRecoveryBegin::Start{recovery_key,normalized_source}
    }

    /// Upstream `finally`: every recovery start removes its per-start entry whether it succeeds,
    /// fails or becomes stale.
    pub fn finish(&mut self,recovery_key:&str){self.in_flight.remove(recovery_key);}

    /// Successful ordinary playback clears the failed-source marker in upstream playback controllers.
    pub fn clear_last_source(&mut self){self.last_audio_recovery_source=None}
    pub fn last_source(&self)->Option<&str>{self.last_audio_recovery_source.as_deref()}
    pub fn in_flight(&self,recovery_key:&str)->bool{self.in_flight.contains(recovery_key)}
}
