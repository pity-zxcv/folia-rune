use folia_core::{get_playback_song_key,is_local_playback_song,is_navidrome_playback_song};
use serde_json::Value;

fn queue_loop_mode<'a>(loop_mode:&'a str,is_fm_mode:bool)->&'a str{if is_fm_mode{"off"}else{loop_mode}}
fn next_queue_index(queue_length:usize,current_index:isize,loop_mode:&str)->isize{
    if queue_length==0{return -1}
    if current_index<0{return 0}
    if current_index<queue_length as isize-1{return current_index+1}
    if loop_mode=="all"{0}else{-1}
}
fn queue_index_of(queue:&[Value],song:&Value)->isize{
    let key=get_playback_song_key(song);
    queue.iter().position(|candidate|get_playback_song_key(candidate)==key).map(|index|index as isize).unwrap_or(-1)
}

/// The next song mpv should have appended for gapless playback. Async source loading, timers, React and mpv IPC
/// are host boundaries; `route_is_hifi` injects upstream's `routeFor` decision.
#[allow(clippy::too_many_arguments)]
pub fn hifi_gapless_next_song(
    playback_route:&str,
    current_track_key:Option<&str>,
    current_song_key:Option<&str>,
    promoted_by_gapless:bool,
    load_state:&str,
    engine_track_key:Option<&str>,
    engine_status:Option<&str>,
    play_queue:&[Value],
    current_song:Option<&Value>,
    loop_mode:&str,
    is_fm_mode:bool,
    route_is_hifi:impl Fn(&str,&str)->bool,
)->Option<Value>{
    if playback_route!="hifi"||current_track_key.is_none()||promoted_by_gapless||load_state!="ready"{return None}
    if engine_track_key!=current_track_key||!matches!(engine_status,Some("playing"|"paused")){return None}
    if loop_mode=="one"{return None}
    let current_song=current_song?;
    let current_key=current_song_key?;
    if get_playback_song_key(current_song)!=current_key{return None}
    let mode=queue_loop_mode(loop_mode,is_fm_mode);
    let next_index=next_queue_index(play_queue.len(),queue_index_of(play_queue,current_song),mode);
    let next=if next_index>=0{play_queue.get(next_index as usize)?}else{return None};
    let song_key=get_playback_song_key(next);
    if song_key==current_key{return None}
    let kind=if is_local_playback_song(next){"local"}else if is_navidrome_playback_song(next){"navidrome"}else{"online"};
    if kind!="local"&&kind!="navidrome"{return None}
    route_is_hifi(kind,&song_key).then(||next.clone())
}

pub const GAPLESS_PRELOAD_DELAY_MS:u64=2000;
