//! Queue pure transforms ported from Electron `utils/queueReorder.ts`,
//! `utils/queueBatchOperations.ts` and the `queueIndexOf` part of
//! `utils/playbackNeighbors.ts`. Songs are JSON values; keys come from
//! `get_playback_song_key`, exactly as upstream.
//!
//! Documented deviation: upstream's `findCurrentQueueIndex` prefers the entry
//! that is the very OBJECT playing (reference identity) before falling back to
//! the key. Rust JSON values have no reference identity, so structural equality
//! takes its place. The difference appears only when two structurally identical
//! entries are queued and one of them is the playing object — the port then
//! answers the first matching entry where upstream answers the exact one.
//! Practically nil: structurally identical entries are interchangeable.

use serde_json::Value;

use crate::playback_guards::{get_playback_song_key, is_stage_playback_song};

fn is_integer_index(index: f64) -> bool {
    index.fract() == 0.0
}

/// `moveQueueItem` verbatim: move the entry at `from` so it sits at `to` after
/// the move. Same indices or any out-of-range/non-integer index returns the
/// queue unchanged (callers compare to detect no-ops); never mutates.
pub fn move_queue_item(queue: &[Value], from: f64, to: f64) -> Vec<Value> {
    let length = queue.len() as f64;
    let in_range = |index: f64| is_integer_index(index) && index >= 0.0 && index < length;
    if from == to || !in_range(from) || !in_range(to) {
        return queue.to_vec();
    }
    let mut next = queue.to_vec();
    let item = next.remove(from as usize);
    next.insert(to as usize, item);
    next
}

/// `moveQueueItemToNext` verbatim: move the entry at `index` right after the
/// current entry (`current_index`, -1 when the playing song is not queued —
/// then it goes to the front). Insert position is computed as
/// `current_index + 1` BEFORE the removal; inserting after the removal lands
/// it right behind the current song, including when the current song is last
/// (the target must not be clamped to length - 1 or it would land in front).
pub fn move_queue_item_to_next(queue: &[Value], index: f64, current_index: i64) -> Vec<Value> {
    let target = current_index + 1;
    if !is_integer_index(index)
        || index < 0.0
        || index as usize >= queue.len()
        || index as i64 == current_index
        || index as i64 == target
    {
        return queue.to_vec();
    }
    let adjusted = if (index as i64) < target { target - 1 } else { target };
    move_queue_item(queue, index, adjusted as f64)
}

/// `canSaveQueueAsPlaylist` verbatim: a current song exists and the queue holds
/// at least one sourced song (local, navidrome, any online provider, mixed).
/// Stage songs have no source; an all-stage queue cannot be saved.
pub fn can_save_queue_as_playlist(current_song: Option<&Value>, queue: &[Value]) -> bool {
    current_song.is_some() && queue.iter().any(|song| !is_stage_playback_song(song))
}

/// `queueIndexOf` verbatim: the index of the first entry with the song's
/// playback key, -1 when absent or the song is null. Compared by key, not
/// object: the same song restored from cache or re-sourced is another object.
pub fn queue_index_of(queue: &[Value], song: Option<&Value>) -> i64 {
    match song {
        None => -1,
        Some(song) => queue_index_of_key(queue, &get_playback_song_key(song)),
    }
}

/// `queueIndexOfKey` verbatim, for callers holding only the key.
pub fn queue_index_of_key(queue: &[Value], song_key: &str) -> i64 {
    queue
        .iter()
        .position(|song| get_playback_song_key(song) == song_key)
        .map(|index| index as i64)
        .unwrap_or(-1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueBatchAction {
    Remove,
    Next,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueBatchResult {
    pub next_queue: Vec<Value>,
    pub affected_count: usize,
    pub skipped_current_count: usize,
    pub changed: bool,
}

/// Upstream `findCurrentQueueIndex`: the entry that is the very object playing
/// (here: structurally equal), else the first entry of the same song by key.
fn find_current_queue_index(queue: &[Value], current_song: Option<&Value>) -> i64 {
    let Some(current) = current_song else { return -1 };
    if let Some(exact) = queue.iter().position(|song| song == current) {
        return exact as i64;
    }
    queue_index_of(queue, Some(current))
}

/// `applyQueueBatchOperation` verbatim: one atomic queue transformation that
/// preserves duplicate occurrences and relative order, protecting the current
/// song from selection.
pub fn apply_queue_batch_operation(
    queue: &[Value],
    target_indices: &[i64],
    current_song: Option<&Value>,
    action: QueueBatchAction,
) -> QueueBatchResult {
    let current_index = find_current_queue_index(queue, current_song);
    let mut requested: Vec<usize> = target_indices
        .iter()
        .filter(|index| **index >= 0 && (**index as usize) < queue.len())
        .map(|index| *index as usize)
        .collect();
    requested.sort_unstable();
    requested.dedup();
    let mut skipped_current_count = 0;
    if current_index >= 0 {
        if let Some(position) = requested.iter().position(|index| *index == current_index as usize) {
            requested.remove(position);
            skipped_current_count = 1;
        }
    }
    let selected_entries: Vec<(usize, Value)> = queue
        .iter()
        .enumerate()
        .filter(|(index, _)| requested.contains(index))
        .map(|(index, song)| (index, song.clone()))
        .collect();

    if selected_entries.is_empty() {
        return QueueBatchResult {
            next_queue: queue.to_vec(),
            affected_count: 0,
            skipped_current_count,
            changed: false,
        };
    }

    let remaining: Vec<Value> = queue
        .iter()
        .enumerate()
        .filter(|(index, _)| !requested.contains(index))
        .map(|(_, song)| song.clone())
        .collect();
    let next_queue = match action {
        QueueBatchAction::Remove => remaining,
        QueueBatchAction::End => {
            let mut next = remaining;
            next.extend(selected_entries.iter().map(|(_, song)| song.clone()));
            next
        }
        QueueBatchAction::Next => {
            // The anchor is the playing ENTRY, found in the remainder by structural
            // equality (upstream: `remainingQueue.indexOf(currentSongEntry)`).
            let insert_index = if current_index >= 0 {
                let current_entry = &queue[current_index as usize];
                remaining
                    .iter()
                    .position(|song| song == current_entry)
                    .map(|anchor| anchor + 1)
                    .unwrap_or(0)
            } else {
                0
            };
            let mut next = remaining[..insert_index.min(remaining.len())].to_vec();
            next.extend(selected_entries.iter().map(|(_, song)| song.clone()));
            next.extend_from_slice(&remaining[insert_index.min(remaining.len())..]);
            next
        }
    };

    let changed = next_queue.len() != queue.len() || next_queue.iter().zip(queue.iter()).any(|(a, b)| a != b);
    QueueBatchResult {
        next_queue,
        affected_count: selected_entries.len(),
        skipped_current_count,
        changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn online_song(id: i64) -> Value {
        json!({
            "id": id,
            "name": format!("Online {id}"),
            "artists": [],
            "album": {"id": 1, "name": "Album"},
            "durationMs": 1000,
            "sourceRef": {"kind": "online", "providerId": "netease", "mediaId": id.to_string()},
        })
    }

    fn local_song(id: i64) -> Value {
        json!({
            "id": id,
            "name": format!("Local {id}"),
            "artists": [],
            "album": {"id": 1, "name": "Album"},
            "durationMs": 1000,
            "isLocal": true,
            "localRef": {"songId": format!("local-{id}")},
        })
    }

    fn letters() -> Vec<Value> {
        ["a", "b", "c", "d"].iter().map(|s| json!(s)).collect()
    }

    // Replicates upstream queueReorder.test.ts moveQueueItem cases.
    #[test]
    fn move_item_down_and_up() {
        let q = letters();
        let moved = move_queue_item(&q, 0.0, 2.0);
        assert_eq!(moved, [json!("b"), json!("c"), json!("a"), json!("d")]);
        let moved = move_queue_item(&q, 3.0, 1.0);
        assert_eq!(moved, [json!("a"), json!("d"), json!("b"), json!("c")]);
        let moved = move_queue_item(&q, 1.0, 3.0);
        assert_eq!(moved, [json!("a"), json!("c"), json!("d"), json!("b")]);
    }

    #[test]
    fn move_item_noop_and_out_of_range() {
        let q = vec![json!("a"), json!("b"), json!("c")];
        assert_eq!(move_queue_item(&q, 1.0, 1.0), q);
        assert_eq!(move_queue_item(&q, -1.0, 1.0), q);
        assert_eq!(move_queue_item(&q, 0.0, 3.0), q);
        assert_eq!(move_queue_item(&q, 1.5, 0.0), q);
        assert!(move_queue_item(&[], 0.0, 0.0).is_empty());
        let moved = move_queue_item(&q, 0.0, 2.0);
        assert_eq!(q, vec![json!("a"), json!("b"), json!("c")], "input never mutated");
        assert_ne!(moved, q);
    }

    // Replicates upstream moveQueueItemToNext cases incl. the current-at-tail rule.
    #[test]
    fn move_to_next_lands_after_current_even_at_tail() {
        let q = vec![json!("a"), json!("b"), json!("c")];
        assert_eq!(move_queue_item_to_next(&q, 0.0, 2), [json!("b"), json!("c"), json!("a")]);
        let q5: Vec<Value> = ["a", "b", "c", "d", "e"].iter().map(|s| json!(s)).collect();
        assert_eq!(move_queue_item_to_next(&q5, 4.0, 1), [json!("a"), json!("b"), json!("e"), json!("c"), json!("d")]);
        assert_eq!(move_queue_item_to_next(&q5, 0.0, 3), [json!("b"), json!("c"), json!("d"), json!("a"), json!("e")]);
    }

    #[test]
    fn move_to_next_front_without_current_and_noops() {
        let q = vec![json!("a"), json!("b"), json!("c")];
        assert_eq!(move_queue_item_to_next(&q, 2.0, -1), [json!("c"), json!("a"), json!("b")]);
        assert_eq!(move_queue_item_to_next(&q, 0.0, -1), q);
        let q4 = letters();
        assert_eq!(move_queue_item_to_next(&q4, 1.0, 1), q4);
        assert_eq!(move_queue_item_to_next(&q4, 2.0, 1), q4);
        assert_eq!(move_queue_item_to_next(&q4, 4.0, 1), q4);
        assert_eq!(move_queue_item_to_next(&q4, -1.0, 1), q4);
    }

    // Replicates upstream canSaveQueueAsPlaylist cases.
    #[test]
    fn save_queue_needs_current_and_sourced_entries() {
        let queue = vec![local_song(1), local_song(2)];
        assert!(can_save_queue_as_playlist(Some(&queue[0]), &queue));
        assert!(!can_save_queue_as_playlist(Some(&queue[0]), &[]));
        assert!(!can_save_queue_as_playlist(None, &queue));
        assert!(can_save_queue_as_playlist(Some(&online_song(9)), &[online_song(9), online_song(10)]));
        assert!(can_save_queue_as_playlist(Some(&local_song(1)), &[local_song(1), online_song(2)]));
        let mut stage = online_song(3);
        stage["isStage"] = json!(true);
        assert!(!can_save_queue_as_playlist(Some(&stage), std::slice::from_ref(&stage)));
        assert!(can_save_queue_as_playlist(Some(&stage), &[stage.clone(), local_song(1)]));
    }

    fn plain_song(id: i64, name: &str) -> Value {
        json!({
            "id": id,
            "name": name,
            "artists": [],
            "album": {"id": 1, "name": "Album"},
            "durationMs": 1000,
        })
    }

    fn ids(queue: &[Value]) -> Vec<i64> {
        queue.iter().map(|song| song["id"].as_i64().unwrap()).collect()
    }

    // Replicates upstream queueBatchOperations.test.ts scenarios.
    #[test]
    fn batch_remove_protects_current() {
        let queue = vec![plain_song(1, "1"), plain_song(2, "2"), plain_song(3, "3")];
        let result = apply_queue_batch_operation(&queue, &[0, 2], Some(&queue[0]), QueueBatchAction::Remove);
        assert_eq!(ids(&result.next_queue), [1, 2]);
        assert_eq!(result.affected_count, 1);
        assert_eq!(result.skipped_current_count, 1);
    }

    #[test]
    fn batch_next_keeps_original_order() {
        let queue: Vec<Value> = (1..=5).map(|i| plain_song(i, &i.to_string())).collect();
        let result = apply_queue_batch_operation(&queue, &[3, 1], Some(&queue[0]), QueueBatchAction::Next);
        assert_eq!(ids(&result.next_queue), [1, 2, 4, 3, 5]);
    }

    #[test]
    fn batch_end_moves_only_targeted_duplicate() {
        let duplicate = plain_song(2, "Duplicate");
        let queue = vec![
            plain_song(1, "1"),
            duplicate.clone(),
            plain_song(3, "3"),
            duplicate,
            plain_song(4, "4"),
        ];
        let result = apply_queue_batch_operation(&queue, &[1], Some(&queue[0]), QueueBatchAction::End);
        assert_eq!(result.next_queue, [queue[0].clone(), queue[2].clone(), queue[3].clone(), queue[4].clone(), queue[1].clone()]);
        assert_eq!(result.affected_count, 1);
    }

    #[test]
    fn batch_prefers_exact_entry_then_key() {
        let first = plain_song(1, "first entry");
        let second = plain_song(1, "second entry");
        let queue = vec![first.clone(), plain_song(2, "2"), second.clone(), plain_song(3, "3")];

        let removed = apply_queue_batch_operation(&queue, &[0, 2], Some(&second), QueueBatchAction::Remove);
        assert_eq!(removed.next_queue, [queue[1].clone(), second.clone(), queue[3].clone()]);
        assert_eq!(removed.skipped_current_count, 1);

        let moved_next = apply_queue_batch_operation(&queue, &[3], Some(&second), QueueBatchAction::Next);
        assert_eq!(moved_next.next_queue, [first.clone(), queue[1].clone(), second.clone(), queue[3].clone()]);
        assert!(!moved_next.changed);

        // A copy of the song that is no entry of the queue: the first entry with its key.
        let by_key = apply_queue_batch_operation(&queue, &[0, 2], Some(&plain_song(1, "1")), QueueBatchAction::Remove);
        assert_eq!(by_key.next_queue, [first.clone(), queue[1].clone(), queue[3].clone()]);
        assert_eq!(by_key.skipped_current_count, 1);
    }

    #[test]
    fn batch_no_change_when_only_current_targeted() {
        let queue = vec![plain_song(1, "1"), plain_song(2, "2")];
        let result = apply_queue_batch_operation(&queue, &[0], Some(&queue[0]), QueueBatchAction::Remove);
        assert!(!result.changed);
        assert_eq!(result.next_queue, queue);
    }

    #[test]
    fn queue_index_of_matches_by_key_not_object() {
        let queue = vec![online_song(1), online_song(2)];
        assert_eq!(queue_index_of(&queue, Some(&online_song(2))), 1);
        assert_eq!(queue_index_of(&queue, Some(&online_song(9))), -1);
        assert_eq!(queue_index_of(&queue, None), -1);
    }
}
