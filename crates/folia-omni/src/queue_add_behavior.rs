// Fixture-verified queue insertion rules from upstream src/utils/queueAddBehavior.ts.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueAddInsertBehavior {
    Append,
    Next,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueAddBehaviorResult {
    pub next_queue: Vec<Value>,
    pub affected_songs: Vec<Value>,
    pub changed: bool,
}

pub fn playback_song_key(song: &Value) -> String {
    folia_core::get_playback_song_key(song)
}

fn sequence_changed(next_queue: &[Value], queue: &[Value]) -> bool {
    next_queue.len() != queue.len()
        || next_queue.iter().enumerate().any(|(index, song)| {
            Some(playback_song_key(song)) != queue.get(index).map(playback_song_key)
        })
}

pub fn apply_queue_add_behavior(
    queue: &[Value],
    songs: &[Value],
    current_song: Option<&Value>,
    behavior: QueueAddInsertBehavior,
) -> QueueAddBehaviorResult {
    let current_key = current_song.map(playback_song_key);
    let mut seen = std::collections::HashSet::new();
    let mut targets = Vec::new();
    for song in songs {
        let key = playback_song_key(song);
        if Some(&key) == current_key.as_ref() || seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        targets.push(song.clone());
    }
    if targets.is_empty() {
        return QueueAddBehaviorResult { next_queue: queue.to_vec(), affected_songs: targets, changed: false };
    }

    let without_targets = queue
        .iter()
        .filter(|song| !seen.contains(&playback_song_key(song)))
        .cloned()
        .collect::<Vec<_>>();
    let next_queue = if behavior == QueueAddInsertBehavior::Append {
        let mut next = without_targets;
        next.extend(targets.iter().cloned());
        next
    } else {
        let anchor = current_song.map(|song| crate::queue_index_of(&without_targets, Some(song))).unwrap_or(-1);
        if anchor == -1 {
            let mut next = targets.clone();
            next.extend(without_targets);
            next
        } else {
            let anchor = anchor as usize;
            let mut next = without_targets[..=anchor].to_vec();
            next.extend(targets.iter().cloned());
            next.extend(without_targets[anchor + 1..].iter().cloned());
            next
        }
    };
    let changed = sequence_changed(&next_queue, queue);
    QueueAddBehaviorResult { next_queue, affected_songs: targets, changed }
}

pub fn queue_for_playing_now(
    queue: &[Value],
    song: &Value,
    current_song: Option<&Value>,
    behavior: QueueAddInsertBehavior,
) -> Vec<Value> {
    if crate::queue_index_of(queue, Some(song)) != -1 {
        return queue.to_vec();
    }
    let base = if !queue.is_empty() {
        queue.to_vec()
    } else {
        current_song.map(|song| vec![song.clone()]).unwrap_or_default()
    };
    let result = apply_queue_add_behavior(&base, &[song.clone()], current_song, behavior);
    if crate::queue_index_of(&result.next_queue, Some(song)) == -1 {
        let mut next = result.next_queue;
        next.push(song.clone());
        next
    } else {
        result.next_queue
    }
}
