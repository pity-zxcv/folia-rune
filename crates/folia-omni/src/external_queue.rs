use folia_core::get_playback_song_key;
use serde_json::Value;
use std::collections::HashSet;

fn queue_index_of(queue: &[Value], song: &Value) -> isize {
    let key = get_playback_song_key(song);
    queue.iter().position(|entry| get_playback_song_key(entry) == key).map(|index| index as isize).unwrap_or(-1)
}

fn next_queue_index(queue_length: usize, current_index: isize, loop_mode: &str) -> isize {
    if queue_length == 0 {
        return -1;
    }
    if current_index < 0 {
        return 0;
    }
    if current_index < queue_length as isize - 1 {
        return current_index + 1;
    }
    if loop_mode == "all" { 0 } else { -1 }
}

/// Contiguous distinct playable online successors belonging to the current external provider.
pub fn external_queue_successors(
    song: &Value,
    queue: &[Value],
    mode: &str,
    is_fm: bool,
    is_playable: impl Fn(&Value) -> bool,
) -> Vec<Value> {
    if mode == "one"
        || is_fm
        || song.get("sourceRef").and_then(|reference| reference.get("kind")).and_then(Value::as_str) != Some("online")
    {
        return Vec::new();
    }
    let mut index = queue_index_of(queue, song);
    if index < 0 {
        return Vec::new();
    }
    let provider_id = song.get("sourceRef").and_then(|reference| reference.get("providerId")).and_then(Value::as_str);
    let mut seen = HashSet::from([get_playback_song_key(song)]);
    let mut result = Vec::new();
    for _ in 0..queue.len() {
        if result.len() >= 2 {
            break;
        }
        index = next_queue_index(queue.len(), index, mode);
        if index < 0 {
            break;
        }
        let Some(next) = queue.get(index as usize) else { break };
        let same_provider = next.get("sourceRef").and_then(|reference| reference.get("kind")).and_then(Value::as_str)
            == Some("online")
            && next.get("sourceRef").and_then(|reference| reference.get("providerId")).and_then(Value::as_str)
                == provider_id;
        let key = get_playback_song_key(next);
        if !same_provider || seen.contains(&key) {
            break;
        }
        if !is_playable(next) {
            continue;
        }
        result.push(next.clone());
        seen.insert(key);
    }
    result
}
