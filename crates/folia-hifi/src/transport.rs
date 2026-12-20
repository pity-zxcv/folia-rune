use serde_json::{Value,json};

#[derive(Clone,Debug,PartialEq)]
pub enum HifiTransportAction{
    Resume{mark_playing:bool},
    Pause{position_sec:f64},
    Seek{target_sec:f64},
    None,
}

impl HifiTransportAction{
    pub fn as_json(&self)->Value{match self{
        Self::Resume{mark_playing}=>json!({"kind":"resume","markPlaying":mark_playing}),
        Self::Pause{position_sec}=>json!({"kind":"pause","positionSec":position_sec}),
        Self::Seek{target_sec}=>json!({"kind":"seek","targetSec":target_sec}),
        Self::None=>json!({"kind":"none"}),
    }}
}

fn active(is_hifi_route:bool,has_current_track:bool)->bool{is_hifi_route&&has_current_track}

/// `hifiTransport.resume`: the shim is marked playing before the mpv call when it was paused.
pub fn hifi_transport_resume(is_hifi_route:bool,has_current_track:bool,shim_paused:bool)->HifiTransportAction{
    if !active(is_hifi_route,has_current_track){HifiTransportAction::None}else{HifiTransportAction::Resume{mark_playing:shim_paused}}
}
/// `hifiTransport.pause`: the clock first freezes at the position read by the host.
pub fn hifi_transport_pause(is_hifi_route:bool,has_current_track:bool,position_sec:f64)->HifiTransportAction{
    if !active(is_hifi_route,has_current_track){HifiTransportAction::None}else{HifiTransportAction::Pause{position_sec}}
}
/// `hifiTransport.seek`: non-finite input is ignored; negative targets clamp to zero and pause the clock there.
pub fn hifi_transport_seek(is_hifi_route:bool,has_current_track:bool,position_sec:f64)->HifiTransportAction{
    if !active(is_hifi_route,has_current_track)||!position_sec.is_finite(){HifiTransportAction::None}else{HifiTransportAction::Seek{target_sec:position_sec.max(0.0)}}
}
/// `hifiTransport.isPaused` upstream: no current track counts as paused.
pub fn hifi_transport_is_paused(has_current_track:bool,shim_paused:bool)->bool{!has_current_track||shim_paused}
