use crate::get_playback_source_ref;
use serde_json::{Value,json};

#[derive(Clone,Debug)]
pub struct OnlineLikeCapabilities{
    pub registered:bool,
    pub source_has_likes:bool,
    pub can_like_song:bool,
    pub can_dislike_song:bool,
    pub provider_label:String,
}

pub fn likes_go_to_folia(song:Option<&Value>,online:impl Fn(&str)->OnlineLikeCapabilities)->bool{
    let Some(song)=song else{return false};
    let source=get_playback_source_ref(song);
    let kind=source.get("kind").and_then(Value::as_str);
    if kind==Some("local"){return true}
    if kind!=Some("online"){return false}
    let Some(provider)=source.get("providerId").and_then(Value::as_str)else{return false};
    let capabilities=online(provider);
    capabilities.registered&&!capabilities.source_has_likes
}

pub fn resolve_like_availability(song:Option<&Value>,playback_controls_disabled:bool,is_stage:bool,online:impl Fn(&str)->OnlineLikeCapabilities)->Value{
    let Some(song)=song else{return json!({"disabled":true,"reason":null})};
    if playback_controls_disabled||is_stage{return json!({"disabled":true,"reason":{"key":"status.stageLikeUnavailable"}})}
    let source=get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str)==Some("online"){
        let provider=source.get("providerId").and_then(Value::as_str).unwrap_or("");
        let capabilities=online(provider);
        if !likes_go_to_folia(Some(song),|id|online(id))&&!capabilities.can_like_song{
            return json!({"disabled":true,"reason":{"key":"status.providerLikeUnavailable","params":{"provider":capabilities.provider_label}}})
        }
    }
    json!({"disabled":false,"reason":null})
}

pub fn can_dislike_current_song(song:Option<&Value>,online:impl Fn(&str)->OnlineLikeCapabilities)->bool{
    let Some(song)=song else{return false};
    let source=get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str)!=Some("online"){return false}
    source.get("providerId").and_then(Value::as_str).is_some_and(|provider|online(provider).can_dislike_song)
}
