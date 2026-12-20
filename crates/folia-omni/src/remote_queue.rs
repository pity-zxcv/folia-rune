use crate::{OnlineMusicProviderRegistry,get_song_artist_label,get_song_tag};
use folia_core::get_playback_song_key;
use serde_json::{Value,json};

fn normalize(value:&str)->String{value.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")}

/// Queue rows for the remote snapshot.
pub fn build_remote_queue_items(registry:&OnlineMusicProviderRegistry,queue:&[Value],source_state:crate::SourceState,unavailable_label:&str,video_label:&str,source_missing_label:&str)->Vec<Value>{
    queue.iter().enumerate().map(|(queue_index,song)|{
        let metadata=crate::get_provider_song_metadata(registry,Some(song),None);
        let artist=get_song_artist_label(registry,Some(song),None);
        let mut parts=vec![(queue_index+1).to_string(),song.get("name").and_then(Value::as_str).unwrap_or("").to_owned()];
        parts.extend(metadata.get("artists").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(|artist|artist.get("name").and_then(Value::as_str)).map(str::to_owned).collect::<Vec<_>>());
        if let Some(album)=metadata.pointer("/album/name").and_then(Value::as_str).filter(|x|!x.is_empty()){parts.push(album.to_owned())}
        parts.extend(metadata.get("aliases").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>());
        parts.extend(metadata.get("translatedNames").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>());
        json!({"key":get_playback_song_key(song),"title":song.get("name").and_then(Value::as_str).unwrap_or(""),"artist":artist,"tag":get_song_tag(registry,song,source_state,unavailable_label,video_label,source_missing_label),"searchText":normalize(&parts.join(" "))})
    }).collect()
}
pub fn is_remote_queue_command(command:&Value)->bool{matches!(command.get("type").and_then(Value::as_str),Some("queue-play"|"queue-play-next"|"queue-move-to-end"|"queue-remove"))}
pub fn resolve_remote_queue_index(queue:&[Value],command:&Value)->isize{
    let index=command.get("index").and_then(Value::as_u64).unwrap_or(usize::MAX as u64)as usize;
    let key=command.get("key").and_then(Value::as_str).unwrap_or("");
    if queue.get(index).is_some_and(|song|get_playback_song_key(song)==key){return index as isize}
    queue.iter().position(|song|get_playback_song_key(song)==key).map(|index|index as isize).unwrap_or(-1)
}
pub fn plan_remote_queue_command(queue:&[Value],command:&Value,read_only:bool,display_key:Option<&str>,playing_key:Option<&str>)->isize{
    let index=resolve_remote_queue_index(queue,command);if index<0{return -1}
    let kind=command.get("type").and_then(Value::as_str).unwrap_or("");
    if kind=="queue-play"{return index}
    if read_only{return -1}
    if kind=="queue-move-to-end"{return index}
    let key=get_playback_song_key(&queue[index as usize]);
    if Some(key.as_str())==display_key||Some(key.as_str())==playing_key{-1}else{index}
}
