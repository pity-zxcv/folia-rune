use serde_json::{Value,json};

pub const MAX_QUEUE_PAGE:i64=500;
use crate::folium_dto::{FOLIUM_SONG_REF_POOL_SIZE, FOLIUM_SONG_REF_PREFIX};
pub const LOOP_MODES:[&str;3]=["off","all","one"];

fn error(name:&str,message:String)->Value{json!({"name":name,"message":message})}
fn service_error(message:String)->Value{error("Error",message)}
fn invalid_arguments(problem:String)->Value{error("TypeError",format!("invalid-arguments: {problem}"))}

pub fn permission_error(permission:&str)->Value{service_error(format!("permission-denied:{permission}"))}
pub fn unavailable_error(what:&str,context:&str)->Value{service_error(format!("{what}-unavailable-in-{context}-context"))}

/// Permission first where upstream does so (`control`/`replaceQueue`); then window and host-action registration.
pub fn require_service_action(permission:Option<&str>,permissions:&[String],what:&str,context:&str,host_registered:bool)->Result<(),Value>{
    if let Some(permission)=permission{
        if !permissions.iter().any(|held|held==permission){return Err(permission_error(permission))}
    }
    if context!="main"||!host_registered{Err(unavailable_error(what,context))}else{Ok(())}
}

pub fn validate_seek_seconds(seconds:f64)->Result<f64,Value>{
    if !seconds.is_finite(){Err(service_error("playback.seek requires a finite number of seconds".into()))}else{Ok(seconds.max(0.0))}
}
pub fn validate_lyric_seek_seconds(seconds:f64)->Result<f64,Value>{
    if !seconds.is_finite(){Err(service_error("playback.seekToLyricTime requires a finite number of seconds".into()))}else{Ok(seconds)}
}
pub fn validate_volume(volume:f64)->Result<f64,Value>{
    if !volume.is_finite(){Err(service_error("playback.setVolume requires a finite number".into()))}else{Ok(volume.clamp(0.0,1.0))}
}
pub fn validate_muted(muted:&Value)->Result<bool,Value>{
    muted.as_bool().ok_or_else(||service_error("playback.setMuted requires a boolean".into()))
}
pub fn validate_loop_mode(mode:&str)->Result<(),Value>{
    if LOOP_MODES.contains(&mode){Ok(())}else{Err(service_error(format!("playback.setLoopMode: unknown mode \"{mode}\"")))}
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct QueuePage{pub offset:Option<i64>,pub limit:i64}

pub fn resolve_queue_page(offset:Option<f64>,limit:Option<f64>)->Result<QueuePage,Value>{
    if offset.is_some_and(|value|!value.is_finite()){return Err(service_error("playback.getQueue: offset must be a finite number".into()))}
    if limit.is_some_and(|value|!value.is_finite()){return Err(service_error("playback.getQueue: limit must be a finite number".into()))}
    Ok(QueuePage{
        offset:offset.map(|value|value.floor() as i64),
        limit:limit.map(|value|(value.floor() as i64).clamp(1,MAX_QUEUE_PAGE)).unwrap_or(MAX_QUEUE_PAGE),
    })
}

pub fn validate_queue_index(index:f64)->Result<i64,Value>{
    if index.is_finite()&&index.fract()==0.0{Ok(index as i64)}else{Err(service_error("playback.playQueueItem requires an integer index".into()))}
}

pub fn validate_song_ref(song:&Value)->Result<String,Value>{
    song.get("ref").and_then(Value::as_str).map(str::to_string).ok_or_else(||service_error("song-ref-required: pass a song DTO that came from the host".into()))
}

pub fn queue_replace_refs_of(songs:&Value,options:&Value)->Result<(Vec<String>,String),Value>{
    let Some(songs)=songs.as_array()else{return Err(invalid_arguments("songs must be an array".into()))};
    if songs.len()>FOLIUM_SONG_REF_POOL_SIZE{return Err(invalid_arguments(format!("songs holds more than {FOLIUM_SONG_REF_POOL_SIZE} songs")))}
    let mut refs=Vec::new();
    for (index,song) in songs.iter().enumerate(){
        let valid=song.get("ref").and_then(Value::as_str).is_some_and(|reference|reference.starts_with(FOLIUM_SONG_REF_PREFIX));
        if !valid{return Err(invalid_arguments(format!("songs[{index}] is not a song DTO that came from the host")))}
        refs.push(song["ref"].as_str().unwrap().into());
    }
    let expected=options.get("expectedVersion").and_then(Value::as_str).unwrap_or("");
    if expected.is_empty(){return Err(invalid_arguments("expectedVersion must be a string".into()))}
    Ok((refs,expected.into()))
}
