/// Shared module-level playback-intent and queue-end replay state of the HiFi route transport.
/// playSong, mpv IPC, motion values and player-store writes are host effects.
#[derive(Default)]
pub struct HifiRouteTransportModel{
    intent_bound:bool,
    started_track_key:Option<String>,
    queue_end_replay_key:Option<String>,
    queue_end_start_sec:f64,
}
impl HifiRouteTransportModel{
    pub fn bind_play_intent(&mut self)->HifiPlayIntentGuardBind{self.intent_bound=true;HifiPlayIntentGuardBind}
    pub fn unbind_play_intent(&mut self){self.intent_bound=false;self.started_track_key=None}
    pub fn is_track_started(&self,track_key:&str)->bool{self.started_track_key.as_deref()==Some(track_key)}
    pub fn mark_track_started(&mut self,track_key:&str){self.started_track_key=Some(track_key.into())}
    pub fn spend_play_intent(&mut self,track_key:&str,intent_current:&mut bool){
        if self.started_track_key.as_deref()==Some(track_key){return}
        if self.intent_bound{*intent_current=false}
        self.started_track_key=Some(track_key.into());
    }
    /// Adoption differs from ordinary spend: the intent is consumed even though this track was already marked started.
    pub fn spend_adopted_play_intent(&mut self,track_key:&str,intent_current:&mut bool){
        if self.intent_bound{*intent_current=false}
        self.started_track_key=Some(track_key.into());
    }
    pub fn arm_queue_end_replay(&mut self,track_key:&str){self.queue_end_replay_key=Some(track_key.into());self.queue_end_start_sec=0.0}
    pub fn clear_queue_end_replay(&mut self){self.queue_end_replay_key=None;self.queue_end_start_sec=0.0}
    pub fn pending_queue_end_replay(&self,track_key:Option<&str>)->bool{track_key.is_some()&&self.queue_end_replay_key.as_deref()==track_key}
    pub fn queue_end_start_sec(&self)->f64{self.queue_end_start_sec}
    pub fn note_queue_end_seek(&mut self,time_sec:f64){if self.queue_end_replay_key.is_some(){self.queue_end_start_sec=time_sec}}
    pub fn take_queue_end_replay(&mut self)->Option<(String,f64)>{self.queue_end_replay_key.take().map(|key|(key,self.queue_end_start_sec))}
}
pub struct HifiPlayIntentGuardBind;

#[derive(Clone,Debug,PartialEq)]
pub enum HifiResumeDecision{
    ReplayQueueEnd{start_sec:f64},
    LoadDeferred,
    RetryBusyDevice,
    ResumeMpv,
}

pub fn resume_hifi_playback_decision(has_pending_queue_end:bool,pending_start_sec:f64,has_current:bool,load_state:&str,waiting_for_device:bool)->(HifiResumeDecision,bool){
    if has_pending_queue_end{return (HifiResumeDecision::ReplayQueueEnd{start_sec:pending_start_sec},false)}
    if has_current&&load_state=="deferred"{return (HifiResumeDecision::LoadDeferred,false)}
    if has_current&&waiting_for_device{return (HifiResumeDecision::RetryBusyDevice,false)}
    (HifiResumeDecision::ResumeMpv,true)
}

#[derive(Clone,Debug,PartialEq)]
pub enum HifiSeekDecision{
    NotHifiRoute,
    IgnoredNonFinite,
    DeferredOrAbsentMpv{target_sec:f64,start_deferred_load:bool,update_queue_end_replay:bool},
    SeekMpv{target_sec:f64},
}

pub fn seek_hifi_route_decision(is_hifi_route:bool,time_sec:f64,has_pending_queue_end:bool,load_state:&str,waiting_for_device:bool,resume:bool)->HifiSeekDecision{
    if !is_hifi_route{return HifiSeekDecision::NotHifiRoute}
    if !time_sec.is_finite(){return HifiSeekDecision::IgnoredNonFinite}
    let target=time_sec.max(0.0);
    if has_pending_queue_end||load_state=="deferred"||waiting_for_device{
        return HifiSeekDecision::DeferredOrAbsentMpv{target_sec:target,start_deferred_load:!resume&&!waiting_for_device&&load_state=="deferred",update_queue_end_replay:has_pending_queue_end}
    }
    HifiSeekDecision::SeekMpv{target_sec:target}
}
