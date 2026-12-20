use serde_json::{Value,json};

pub const START_NEAR_END_SEC:f64=0.5;

pub fn song_duration_sec(duration_ms:Option<f64>)->Option<f64>{
    duration_ms.filter(|duration|duration.is_finite()&&*duration>0.0).map(|duration|duration/1000.0)
}

pub fn hifi_load_start_sec(start_sec:f64,duration_sec:Option<f64>)->f64{
    if !start_sec.is_finite()||start_sec<=0.0{return 0.0}
    if duration_sec.is_some_and(|duration|duration.is_finite()&&start_sec>=duration-START_NEAR_END_SEC){return 0.0}
    start_sec
}

/// The source request sent to the main process. Local byte transfer and credentials are host boundaries.
pub fn hifi_source_request(source:&Value,local_source_key:Option<&str>)->Value{
    if source.get("kind").and_then(Value::as_str)==Some("local"){
        let file=source.get("file").cloned().unwrap_or(Value::Null);
        let local=source.get("localSong").cloned().unwrap_or(Value::Null);
        let mime=file.get("type").and_then(Value::as_str).filter(|v|!v.is_empty()).or_else(||local.get("mimeType").and_then(Value::as_str)).unwrap_or("");
        return json!({"kind":"local","sourceKey":local_source_key.unwrap_or(""),"size":file.get("size").and_then(Value::as_u64).unwrap_or(0),"mimeType":mime,"fileName":local.get("fileName").and_then(Value::as_str).unwrap_or("")})
    }
    let carrier=source.get("carrier").and_then(|carrier|carrier.get("navidromeData")).cloned().unwrap_or(Value::Null);
    let id=carrier.get("id").and_then(Value::as_str).unwrap_or("");
    let file_name=carrier.get("suffix").and_then(Value::as_str).filter(|suffix|!suffix.is_empty()).map(|suffix|format!("{id}.{suffix}")).unwrap_or_else(||id.to_owned());
    json!({"kind":"navidrome","url":source.get("streamUrl").and_then(Value::as_str).unwrap_or(""),"fileName":file_name})
}

pub const WEB_HANDOVER_WINDOW_MS:u64=6000;
pub const BUSY_RETRY_COUNT:usize=3;
pub const BUSY_RETRY_DELAY_MS:u64=1500;

/// Identity of one load job for the lifecycle decisions. The song/source payload and IPC future stay host-side.
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct HifiLoadJobIdentity{
    pub attempt:u64,
    pub track_key:String,
}

impl HifiLoadJobIdentity{
    pub fn new(attempt:u64,track_key:&str)->Self{Self{attempt,track_key:track_key.into()}}
}

/// Stateful lifecycle behind `hifiTrackLoad.ts`: retired source keys, the deferred restore job and the
/// DEVICE_BUSY retry job. Timers, mpv IPC, clocks and the track store itself remain host boundaries.
#[derive(Clone,Debug,Default)]
pub struct HifiLoadLifecycle{
    retired_source_keys:Vec<String>,
    deferred:Option<HifiLoadJobIdentity>,
    busy:Option<HifiLoadJobIdentity>,
}

impl HifiLoadLifecycle{
    /// `retireHifiSourceKey`: a replaced local file is not unregistered until the next load is settled/deferred.
    pub fn retire_source_key(&mut self,source_key:&str){if !self.retired_source_keys.iter().any(|key|key==source_key){self.retired_source_keys.push(source_key.into())}}
    /// `unregisterRetiredSources`: returns the keys the host must unregister. A key still held by the current
    /// track is skipped but, exactly like upstream, still leaves the retirement set.
    pub fn unregister_retired_sources(&mut self,keep_source_key:Option<&str>)->Vec<String>{
        // JavaScript Set iteration order is insertion order; duplicates never move to the end.
        let unregister=self.retired_source_keys.iter().filter(|key|Some(key.as_str())!=keep_source_key).cloned().collect::<Vec<_>>();
        self.retired_source_keys.clear();
        unregister
    }
    pub fn retirements_pending(&self)->bool{!self.retired_source_keys.is_empty()}

    pub fn defer(&mut self,job:HifiLoadJobIdentity){self.deferred=Some(job)}
    pub fn drop_deferred(&mut self){self.deferred=None}
    /// `loadDeferredHifiTrack`'s gate. Upstream does not clear an invalid deferred job here; a new begin drops it.
    pub fn deferred_job_to_load(&self,current_track_key:Option<&str>,load_state:&str,attempt_current:impl Fn(u64)->bool)->Option<HifiLoadJobIdentity>{
        let job=self.deferred.as_ref()?;
        (load_state=="deferred"&&current_track_key==Some(job.track_key.as_str())&&attempt_current(job.attempt)).then(||job.clone())
    }
    /// The caller passed the gate and is about to load, the point at which upstream clears `deferredJob`.
    pub fn take_deferred_for_load(&mut self,current_track_key:Option<&str>,load_state:&str,attempt_current:impl Fn(u64)->bool)->Option<HifiLoadJobIdentity>{
        let job=self.deferred_job_to_load(current_track_key,load_state,attempt_current)?;
        self.deferred=None;
        Some(job)
    }

    pub fn note_device_busy(&mut self,job:HifiLoadJobIdentity){self.busy=Some(job)}
    pub fn clear_device_busy(&mut self){self.busy=None}
    /// `isHifiTrackWaitingForDevice`: all five facts must still agree, including that the job's begin attempt is current.
    pub fn waiting_for_device(&self,track_key:Option<&str>,current_track_key:Option<&str>,load_state:&str,load_error:Option<&str>,attempt_current:impl Fn(u64)->bool)->bool{
        let Some(job)=&self.busy else{return false};
        track_key.is_some()
            && current_track_key==track_key
            && Some(job.track_key.as_str())==track_key
            && load_state=="failed"
            && load_error==Some("DEVICE_BUSY")
            && attempt_current(job.attempt)
    }
    /// `retryBusyHifiTrack`'s gate; the busy job is consumed only when every part of the gate passes.
    pub fn take_busy_retry(&mut self,current_track_key:Option<&str>,load_state:&str,load_error:Option<&str>,attempt_current:impl Fn(u64)->bool)->Option<HifiLoadJobIdentity>{
        let key=self.busy.as_ref().map(|job|job.track_key.as_str());
        if !self.waiting_for_device(key,current_track_key,load_state,load_error,attempt_current){return None}
        self.busy.take()
    }
}

/// Retry budget chosen once after the first load answer, as upstream does. The window is measured from the
/// Web-engine handoff to that answer, not refreshed between retries; three retries mean four load attempts total.
pub fn busy_retries_left(now_ms:u64,web_engine_left_at_ms:Option<u64>)->usize{
    match web_engine_left_at_ms{
        Some(left)if now_ms.saturating_sub(left)<=WEB_HANDOVER_WINDOW_MS=>BUSY_RETRY_COUNT,
        _=>0,
    }
}

/// One iteration of upstream's retry loop. The caller evaluates currentness after each timer as well; this is
/// the synchronous decrement/gate for the state at the loop head.
pub fn busy_retry_continue(retries_left:&mut usize,device_busy:bool,attempt_current:bool)->bool{
    if *retries_left==0||!device_busy||!attempt_current{return false}
    *retries_left-=1;
    true
}
