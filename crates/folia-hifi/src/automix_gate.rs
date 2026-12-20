use folia_core::{get_playback_song_key,is_local_playback_song,is_navidrome_playback_song};
use serde_json::Value;

fn queue_loop_mode<'a>(loop_mode:&'a str,is_fm_mode:bool)->&'a str{if is_fm_mode{"off"}else{loop_mode}}
fn next_queue_index(queue_length:usize,current_index:isize,loop_mode:&str)->isize{
    if queue_length==0{return -1}
    if current_index<0{return 0}
    if current_index<queue_length as isize-1{return current_index+1}
    if loop_mode=="all"{0}else{-1}
}
fn queue_index_of(queue:&[Value],song:Option<&Value>)->isize{
    let Some(song)=song else{return -1};
    let key=get_playback_song_key(song);
    queue.iter().position(|candidate|get_playback_song_key(candidate)==key).map(|index|index as isize).unwrap_or(-1)
}
fn playback_kind(song:&Value)->&'static str{
    if is_local_playback_song(song){"local"}else if is_navidrome_playback_song(song){"navidrome"}else{"online"}
}
fn routes_hifi(song:Option<&Value>,route_is_hifi:&impl Fn(&str,&str)->bool)->bool{
    let Some(song)=song else{return false};
    let kind=playback_kind(song);
    if kind!="local"&&kind!="navidrome"{return false}
    route_is_hifi(kind,&get_playback_song_key(song))
}

/// Whether HiFi blocks the two-deck automix/crossfade path. React/store subscriptions and route computation are host
/// boundaries; `route_is_hifi` injects upstream `routeFor`.
pub fn hifi_blocks_automix(
    playback_route:&str,
    play_queue:&[Value],
    current_song:Option<&Value>,
    loop_mode:&str,
    is_fm_mode:bool,
    route_is_hifi:impl Fn(&str,&str)->bool,
)->bool{
    if playback_route=="hifi"||routes_hifi(current_song,&route_is_hifi){return true}
    let mode=queue_loop_mode(loop_mode,is_fm_mode);
    let next_index=next_queue_index(play_queue.len(),queue_index_of(play_queue,current_song),mode);
    next_index>=0&&routes_hifi(play_queue.get(next_index as usize),&route_is_hifi)
}
