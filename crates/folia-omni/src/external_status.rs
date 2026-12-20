use serde_json::Value;

pub const STATUS_INTERVAL_MS:u64=500;
pub const STATUS_RETRY_INTERVAL_MS:u64=2_000;
pub const MAX_SAMPLE_AGE_SEC:f64=1.0;
pub const END_TOLERANCE_SEC:f64=0.75;
pub const REPEAT_WRAP_SLACK_SEC:f64=3.0;
pub const HANDOVER_RECLAIM_MS:u64=10_000;

#[derive(Clone,Debug,Default)]
pub struct ExternalStatusSession{
    pub announced:bool,
    pub playing:bool,
    pub starting:bool,
    pub prefetch_ready:bool,
    pub sampled_position:Option<f64>,
    pub live:bool,
    pub ended:bool,
    pub foreign:bool,
    pub seeking:bool,
    pub handed_over:bool,
    pub duration_sec:Option<f64>,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ExternalStatusEffect{
    Ignored,
    BeforeAnnouncement,
    ForeignTrack,
    Starting,
    RepeatWrapPause,
    NoTrackPaused,
    Ended{replayed:bool},
    Playing{went_round:bool,resumed:bool},
    Paused,
}

pub fn valid_duration_sec(ms:f64)->Option<f64>{if ms.is_finite()&&ms>0.0{Some(ms/1000.0)}else{None}}

fn bool_field(status:&Value,name:&str)->bool{status.get(name).and_then(Value::as_bool).unwrap_or(false)}
fn number_field(status:&Value,name:&str)->f64{status.get(name).and_then(Value::as_f64).unwrap_or(f64::NAN)}

/// The deterministic state transition of upstream `applyStatus`. Clock extrapolation, store writes,
/// provider calls and event emission are host boundaries; the effect names those writes.
pub fn apply_external_status(
    session:&mut ExternalStatusSession,
    status:&Value,
    status_for_song:bool,
    loop_one:bool,
    applied_repeat_one:bool,
)->ExternalStatusEffect{
    if session.handed_over{return ExternalStatusEffect::Ignored}
    let position_sec=number_field(status,"positionMs")/1000.0;
    let has_media=!status.get("mediaId").is_none_or(Value::is_null);
    let is_playing=bool_field(status,"isPlaying");
    let status_seeking=bool_field(status,"seeking");
    let previous_sample=session.sampled_position;
    if !session.announced&&!has_media{return ExternalStatusEffect::Ignored}
    if has_media&&!status_for_song{
        if !session.announced{return ExternalStatusEffect::Ignored}
        session.foreign=true;
        session.playing=false;
        session.starting=false;
        session.prefetch_ready=false;
        session.sampled_position=None;
        return ExternalStatusEffect::ForeignTrack;
    }
    session.live=bool_field(status,"live");
    if is_playing&&has_media&&!status_seeking{
        if session.live||session.sampled_position.is_some_and(|sample|position_sec>sample+0.05){session.prefetch_ready=true}
        session.sampled_position=Some(position_sec);
    }else{
        session.prefetch_ready=false;
        session.sampled_position=None;
    }
    let duration=if session.live{None}else{valid_duration_sec(number_field(status,"durationMs"))};
    if let Some(duration)=duration{session.duration_sec=Some(duration)}
    let effective_duration=if session.live{None}else{duration.or(session.duration_sec)};
    let at_end=effective_duration.is_some_and(|duration|position_sec>=duration-END_TOLERANCE_SEC);
    if !session.announced{
        session.playing=is_playing;
        session.seeking=status_seeking;
        if bool_field(status,"ended")||(!is_playing&&at_end){session.ended=true}
        return ExternalStatusEffect::BeforeAnnouncement;
    }
    session.starting=bool_field(status,"starting")&&!is_playing;
    if session.starting{
        session.playing=false;
        return ExternalStatusEffect::Starting;
    }
    if !is_playing&&!bool_field(status,"ended")&&applied_repeat_one&&loop_one&&session.playing
        &&session.duration_sec.is_some()&&previous_sample.is_some()
        &&previous_sample.unwrap()>=session.duration_sec.unwrap()-REPEAT_WRAP_SLACK_SEC
        &&position_sec<REPEAT_WRAP_SLACK_SEC{
        return ExternalStatusEffect::RepeatWrapPause;
    }
    if !has_media{
        if status_seeking&&!session.seeking{session.seeking=true}
        session.foreign=false;
        session.playing=false;
        session.starting=false;
        session.prefetch_ready=false;
        session.sampled_position=None;
        return ExternalStatusEffect::NoTrackPaused;
    }
    session.foreign=false;
    session.seeking=status_seeking;
    if bool_field(status,"ended")||(session.playing&&!is_playing&&at_end){
        return end_external_track(session,loop_one);
    }
    if is_playing{
        if session.ended{session.ended=false}
        let came_from=if session.playing{previous_sample}else{None};
        let went_round=loop_one&&effective_duration.is_some()&&came_from.is_some()
            &&came_from.unwrap()>=effective_duration.unwrap()-REPEAT_WRAP_SLACK_SEC
            &&position_sec<REPEAT_WRAP_SLACK_SEC;
        let resumed=!session.playing;
        session.playing=true;
        session.ended=false;
        return ExternalStatusEffect::Playing{went_round,resumed};
    }
    session.playing=false;
    session.starting=false;
    session.prefetch_ready=false;
    session.sampled_position=None;
    ExternalStatusEffect::Paused
}

pub fn end_external_track(session:&mut ExternalStatusSession,loop_one:bool)->ExternalStatusEffect{
    if session.ended{return ExternalStatusEffect::Ignored}
    if loop_one{
        session.ended=false;
        session.playing=true;
        session.prefetch_ready=false;
        session.sampled_position=None;
        return ExternalStatusEffect::Ended{replayed:true};
    }
    session.ended=true;
    session.playing=false;
    ExternalStatusEffect::Ended{replayed:false}
}

/// `announceExternalPlayback`'s special case: an end sampled before announcement is reported exactly once then.
pub fn announce_external_playback(session:&mut ExternalStatusSession,loop_one:bool)->ExternalStatusEffect{
    if session.announced{return ExternalStatusEffect::Ignored}
    session.announced=true;
    if session.ended{
        session.ended=false;
        return end_external_track(session,loop_one);
    }
    if session.playing{ExternalStatusEffect::Playing{went_round:false,resumed:true}}else{ExternalStatusEffect::Paused}
}
