// Queue previous/next rules and neighbor-facing metadata.

use crate::{OnlineMusicProviderRegistry, resolve_playback_song_artist, resolve_playback_song_cover_url};
use folia_core::get_playback_song_key;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn queue_index_of_key(queue: &[Value], song_key: Option<&str>) -> isize {
    let Some(song_key) = song_key else { return -1 };
    queue.iter().position(|song| get_playback_song_key(song) == song_key).map(|index| index as isize).unwrap_or(-1)
}

pub fn queue_index_of(queue: &[Value], song: Option<&Value>) -> isize {
    song.map(|song| queue_index_of_key(queue, Some(&get_playback_song_key(song)))).unwrap_or(-1)
}

pub fn next_queue_index(queue_length: usize, current_index: isize, loop_mode: &str) -> isize {
    let queue_length = queue_length as isize;
    if queue_length <= 0 {
        return -1;
    }
    if current_index < 0 {
        return 0;
    }
    if current_index < queue_length - 1 {
        return current_index + 1;
    }
    if loop_mode == "all" { 0 } else { -1 }
}

pub fn prev_queue_index(queue_length: usize, current_index: isize, loop_mode: &str) -> isize {
    if current_index > 0 {
        return current_index - 1;
    }
    if loop_mode == "all" { queue_length as isize - 1 } else { -1 }
}

pub fn queue_loop_mode<'a>(loop_mode: &'a str, is_fm_mode: bool) -> &'a str {
    if is_fm_mode { "off" } else { loop_mode }
}

pub fn has_track_after(queue_length: usize, current_index: isize, loop_mode: &str) -> bool {
    let queue_length = queue_length as isize;
    (current_index >= 0 && current_index < queue_length - 1) || (loop_mode == "all" && queue_length > 1)
}

pub fn next_playable_queue_index(
    queue: &[Value],
    current_index: isize,
    loop_mode: &str,
    is_playable: impl Fn(&Value) -> bool,
) -> isize {
    let mut index = current_index;
    for _ in 0..queue.len() {
        index = next_queue_index(queue.len(), index, loop_mode);
        if index < 0 {
            return -1;
        }
        if is_playable(&queue[index as usize]) {
            return index;
        }
    }
    -1
}

pub fn next_playable_queue_song<'a>(
    queue: &'a [Value],
    current_index: isize,
    loop_mode: &str,
    is_playable: impl Fn(&Value) -> bool,
) -> Option<&'a Value> {
    if current_index < 0 {
        return None;
    }
    let mut index = current_index;
    for _ in 1..queue.len() {
        index = next_queue_index(queue.len(), index, loop_mode);
        if index < 0 {
            return None;
        }
        let song = &queue[index as usize];
        if is_playable(song) {
            return Some(song);
        }
    }
    None
}

pub fn fm_needs_top_up_at(queue_length: usize, current_index: isize) -> bool {
    current_index >= queue_length as isize - 2
}

pub fn fm_next_is_unfetched_at(queue_length: usize, current_index: isize) -> bool {
    current_index >= 0 && current_index >= queue_length as isize - 1
}

pub fn has_track_to_skip_to(queue_length: isize, current_index: isize, loop_mode: &str, is_fm_mode: bool) -> bool {
    current_index >= 0
        && ((current_index < queue_length - 1)
            || (loop_mode == "all" && queue_length > 1)
            || (is_fm_mode && current_index >= queue_length - 1))
}

pub fn next_transition_song<'a>(
    queue: &'a [Value],
    current_song: &Value,
    loop_mode: &str,
    is_fm_mode: bool,
) -> Option<&'a Value> {
    let current_key = get_playback_song_key(current_song);
    let index = queue_index_of_key(queue, Some(&current_key));
    if is_fm_mode && fm_next_is_unfetched_at(queue.len(), index) {
        return None;
    }
    let next = if has_track_after(queue.len(), index, loop_mode) {
        let next_index = next_queue_index(queue.len(), index, loop_mode);
        (next_index >= 0).then(|| &queue[next_index as usize])
    } else {
        None
    };
    next.filter(|song| get_playback_song_key(song) != current_key)
}

pub fn can_shuffle_queue(queue_length: usize, is_fm_mode: bool, is_stage_active: bool) -> bool {
    !is_fm_mode && !is_stage_active && queue_length > 1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackNeighbor {
    pub can_go: bool,
    pub key: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackNeighbors {
    pub prev: PlaybackNeighbor,
    pub next: PlaybackNeighbor,
}

fn unknown_neighbor() -> PlaybackNeighbor {
    PlaybackNeighbor { can_go: true, key: None, title: None, artist: None, cover_url: None }
}

fn blocked_neighbor() -> PlaybackNeighbor {
    PlaybackNeighbor { can_go: false, key: None, title: None, artist: None, cover_url: None }
}

pub fn resolve_playback_neighbors(
    registry: &OnlineMusicProviderRegistry,
    play_queue: &[Value],
    current_song: Option<&Value>,
    loop_mode: &str,
    is_fm_mode: bool,
    is_stage_active: bool,
    with_metadata: bool,
) -> PlaybackNeighbors {
    if is_stage_active || current_song.is_none() || play_queue.is_empty() {
        return PlaybackNeighbors { prev: blocked_neighbor(), next: blocked_neighbor() };
    }
    let current_index = queue_index_of(play_queue, current_song);
    let neighbor_at = |index: isize| {
        let song = play_queue.get(index as usize);
        PlaybackNeighbor {
            can_go: true,
            key: song.map(get_playback_song_key),
            title: song.and_then(|song| song.get("name")).and_then(Value::as_str).map(str::to_owned),
            artist: if with_metadata { resolve_playback_song_artist(registry, song) } else { None },
            cover_url: if with_metadata { resolve_playback_song_cover_url(registry, song) } else { None },
        }
    };
    let index_loop_mode = queue_loop_mode(loop_mode, is_fm_mode);
    let prev_index = prev_queue_index(play_queue.len(), current_index, index_loop_mode);
    let next_index = next_queue_index(play_queue.len(), current_index, index_loop_mode);
    let fm_will_fetch = is_fm_mode && fm_next_is_unfetched_at(play_queue.len(), current_index);
    PlaybackNeighbors {
        prev: if prev_index >= 0 { neighbor_at(prev_index) } else { blocked_neighbor() },
        next: if fm_will_fetch {
            unknown_neighbor()
        } else if next_index >= 0 {
            neighbor_at(next_index)
        } else {
            blocked_neighbor()
        },
    }
}
