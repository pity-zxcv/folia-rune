use serde_json::Value;

/// Upstream `canAdopt`: whether the mpv process snapshot is the same song/source and is in a state the
/// rebuilt window may adopt without reloading. Nullness matters, not truthiness: an empty string key would
/// satisfy upstream's `!== null` checks even though ordinary generated keys are never empty.
pub fn can_adopt_hifi_running_snapshot(snapshot:Option<&Value>,song_key:&str,source_kind:&str)->bool{
    let Some(snapshot)=snapshot else{return false};
    snapshot.get("processRunning").and_then(Value::as_bool)==Some(true)
        && snapshot.get("trackKey").is_some_and(|key|!key.is_null())
        && snapshot.get("songKey").and_then(Value::as_str)==Some(song_key)
        && matches!(snapshot.get("status").and_then(Value::as_str),Some("playing"|"paused"))
        && snapshot.get("sourceKind").and_then(Value::as_str)==Some(source_kind)
        && (source_kind!="local"||snapshot.get("localSourceKey").is_some_and(|key|!key.is_null()))
}

/// The synchronous gapless-adoption gate at the head of `beginHifiTrack`, before its first await.
pub fn hifi_gapless_begin_adoption(promoted:Option<&Value>,song_key:&str,source_kind:&str,is_hifi_route:bool)->bool{
    let Some(track)=promoted else{return false};
    is_hifi_route
        && track.get("promotedByGapless").and_then(Value::as_bool)==Some(true)
        && track.get("songKey").and_then(Value::as_str)==Some(song_key)
        && track.get("origin").and_then(Value::as_str)==Some(source_kind)
}
