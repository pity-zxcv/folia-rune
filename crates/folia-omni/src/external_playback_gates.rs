use serde_json::{Value,json};

pub fn omni_can_play_song_externally(external_capability:bool,external_playback_present:bool,route:Option<&str>)->bool{
    external_capability&&external_playback_present&&route!=Some("audio")
}

/// `canPlaySong`: hidden matching-only sources never play; otherwise the internal audio route or the external route.
pub fn can_play_song(source_shown:bool,playback_capability:bool,playback_present:bool,external_capability:bool,external_playback_present:bool,route:Option<&str>,external_can_play:Option<bool>)->bool{
    if !source_shown{return false}
    (playback_capability&&playback_present)
        ||(omni_can_play_song_externally(external_capability,external_playback_present,route)&&external_can_play!=Some(false))
}

pub fn can_play_externally(source_shown:bool,external_capability:bool,external_playback_present:bool,route:Option<&str>)->bool{
    source_shown&&omni_can_play_song_externally(external_capability,external_playback_present,route)
}

pub fn plays_on_surface(can_play_externally:bool,mount_present:bool,route:Option<&str>)->bool{
    can_play_externally&&mount_present&&route==Some("surface")
}

pub fn external_answer_flag(answer:Option<bool>)->bool{answer==Some(true)}

pub fn unsupported_external_playback(provider_id:&str)->Value{
    json!({"name":"OnlineProviderError","message":format!("externalPlayback is not supported by {provider_id}"),"code":"unsupported","providerId":provider_id})
}
