//! "Shuffle in rounds" (`shuffleRoundNoRepeat`): upstream
//! `components/app/playback/shuffle/shuffleRound.ts` + `shuffleRoundState.ts`.
//!
//! When the setting is on, shuffling the queue or shuffle-play groups songs
//! heard this round after the ones not heard yet; a fresh round starts when
//! the whole counted batch has been heard. The remembered round is bound to
//! the batch's fingerprint and the shuffled order's hash — once the queue is
//! reordered or changed by hand it stops being tracked until the next shuffle.

use std::collections::HashSet;

use folia_core::Track;
use serde::{Deserialize, Serialize};

/// The remembered round: which batch (fingerprint), the shuffled order
/// (hash) and the playback keys heard this round.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShuffleRoundState {
    pub fingerprint: String,
    pub order_hash: String,
    pub played: Vec<String>,
}

impl ShuffleRoundState {
    /// A default/empty document means no remembered round (upstream's
    /// `readShuffleRoundState` returns null).
    pub fn is_empty(&self) -> bool {
        self.fingerprint.is_empty()
    }
}

impl folia_store::Domain for ShuffleRoundState {
    const FILE: &'static str = "shuffle_round.toml";
    const SCHEMA_VERSION: u32 = 1;
}

/// Upstream `getPlaybackSongKey` for the port's Track model: online songs key
/// on provider + platform id, everything else on the local row id.
pub fn playback_song_key(track: &Track) -> String {
    match &track.online {
        Some(online) => format!("online:{}:{}", online.provider, online.id),
        None => format!("local:{}", track.id),
    }
}

const FNV_OFFSET: u32 = 0x811c_9dc5;

/// JS `charCodeAt` runs on UTF-16 code units; keys here are ASCII ids, and
/// `encode_utf16` keeps non-ASCII keys identical too.
fn fnv(mut hash: u32, key: &str) -> u32 {
    for unit in key.encode_utf16() {
        hash = (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193);
    }
    // Separator so ["ab", "c"] and ["a", "bc"] never collide.
    (hash ^ 0xff).wrapping_mul(0x0100_0193)
}

fn hash_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> String {
    let mut hash = FNV_OFFSET;
    let mut count = 0usize;
    for key in keys {
        hash = fnv(hash, key);
        count += 1;
    }
    format!("{count}:{hash:x}")
}

/// Fingerprint of a batch: order-independent; adding, removing or swapping a
/// song changes it.
pub fn queue_fingerprint(keys: &[String]) -> String {
    let mut sorted: Vec<&str> = keys.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    hash_keys(sorted)
}

/// Hash of one order: the same batch in another order changes it.
pub fn queue_order_hash(keys: &[String]) -> String {
    hash_keys(keys.iter().map(String::as_str))
}

/// Whether `keys` is the order the remembered round was shuffled into.
pub fn is_round_queue(state: Option<&ShuffleRoundState>, keys: &[String]) -> bool {
    state.is_some_and(|state| state.order_hash == queue_order_hash(keys))
}

/// Uniform Fisher–Yates copy — upstream `utils/shuffledCopy.ts`. `random`
/// returns a value in [0, 1); tests pass a fixed sequence.
pub fn shuffled_copy<T: Clone>(items: &[T], random: &mut dyn FnMut() -> f64) -> Vec<T> {
    let mut result = items.to_vec();
    for index in (1..result.len()).rev() {
        let random_index = ((random() * (index as f64 + 1.0)).floor() as usize).min(index);
        result.swap(index, random_index);
    }
    result
}

/// Outcome of one round shuffle.
#[derive(Debug, Clone, PartialEq)]
pub struct ShuffleForRoundResult<T> {
    pub queue: Vec<T>,
    pub state: ShuffleRoundState,
    pub new_round: bool,
}

/// `shuffleForRound`: `pinned_index` (the playing song) stays at the head and
/// counts as heard; with `-1` the whole batch shuffles (shuffle-play). Songs
/// heard this round go after the fresh ones; when every counted song has been
/// heard (or the batch changed) a new round starts. `counts` only counts
/// playable songs — unplayable rows must never hold a round open.
pub fn shuffle_for_round<T: Clone>(
    songs: &[T],
    key_of: &dyn Fn(&T) -> String,
    pinned_index: i64,
    state: Option<&ShuffleRoundState>,
    counts: &dyn Fn(&T) -> bool,
    random: &mut dyn FnMut() -> f64,
) -> ShuffleForRoundResult<T> {
    let keys: Vec<String> = songs.iter().map(key_of).collect();
    let fingerprint = queue_fingerprint(&keys);
    let pinned = usize::try_from(pinned_index).ok().filter(|index| *index < songs.len());
    let pinned_key = pinned.map(|index| keys[index].clone());
    let mut played: HashSet<String> = match state {
        Some(state) if state.fingerprint == fingerprint => state.played.iter().cloned().collect(),
        _ => HashSet::new(),
    };
    if let Some(key) = &pinned_key {
        played.insert(key.clone());
    }
    let rest: Vec<T> = songs.iter().enumerate().filter(|(index, _)| Some(*index) != pinned).map(|(_, song)| song.clone()).collect();

    let counted: Vec<String> = songs.iter().filter(|song| counts(song)).map(key_of).collect();
    let new_round = !counted.is_empty() && counted.iter().all(|key| played.contains(key));
    let ordered: Vec<T> = if new_round {
        played.clear();
        if let Some(key) = &pinned_key {
            played.insert(key.clone());
        }
        shuffled_copy(&rest, random)
    } else {
        let fresh: Vec<T> = rest.iter().filter(|song| !played.contains(&key_of(song))).cloned().collect();
        let heard: Vec<T> = rest.iter().filter(|song| played.contains(&key_of(song))).cloned().collect();
        let mut ordered = shuffled_copy(&fresh, random);
        ordered.extend(shuffled_copy(&heard, random));
        ordered
    };
    let queue: Vec<T> = match pinned {
        Some(index) => {
            let mut queue = Vec::with_capacity(ordered.len() + 1);
            queue.push(songs[index].clone());
            queue.extend(ordered);
            queue
        }
        None => ordered,
    };
    let order_hash = queue_order_hash(&queue.iter().map(key_of).collect::<Vec<_>>());
    let state = ShuffleRoundState {
        fingerprint,
        order_hash,
        played: keys.into_iter().filter(|key| played.contains(key)).collect(),
    };
    ShuffleForRoundResult { queue, state, new_round }
}

/// Repeat mode as `decideRoundStep` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundLoopMode {
    Off,
    All,
    One,
}

/// What a track change does to the remembered round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoundStep {
    None,
    Write(ShuffleRoundState),
    Reshuffle,
}

/// `decideRoundStep`: only the remembered order counts; the new current song
/// is written as heard, and under list loop a completed round reshuffles —
/// unless no other playable song exists to keep the next round open.
pub fn decide_round_step(
    state: Option<&ShuffleRoundState>,
    keys: &[String],
    current_key: &str,
    counted_keys: &[String],
    loop_mode: RoundLoopMode,
) -> RoundStep {
    let Some(state) = state else { return RoundStep::None };
    if !is_round_queue(Some(state), keys) || !keys.iter().any(|key| key == current_key) {
        return RoundStep::None;
    }
    let mut played = state.played.clone();
    if !played.iter().any(|key| key == current_key) {
        played.push(current_key.to_owned());
    }
    let heard: HashSet<&str> = played.iter().map(String::as_str).collect();
    let complete = !counted_keys.is_empty() && counted_keys.iter().all(|key| heard.contains(key.as_str()));
    let others_counted = counted_keys.iter().any(|key| key != current_key);
    if complete && loop_mode == RoundLoopMode::All && others_counted {
        return RoundStep::Reshuffle;
    }
    if played == state.played {
        RoundStep::None
    } else {
        RoundStep::Write(ShuffleRoundState {
            fingerprint: state.fingerprint.clone(),
            order_hash: state.order_hash.clone(),
            played,
        })
    }
}

/// Runtime random in [0, 1), seeded from the clock like the legacy queue
/// shuffle's xorshift — no external RNG dependency.
pub fn seeded_random() -> impl FnMut() -> f64 {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        | 1;
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;

    fn track(id: i64) -> Track {
        Track { id, title: format!("t{id}"), duration: 100.0, ..Track::default() }
    }

    fn keys(tracks: &[Track]) -> Vec<String> {
        tracks.iter().map(playback_song_key).collect()
    }

    fn key_of(track: &Track) -> String {
        playback_song_key(track)
    }

    fn always(_: &Track) -> bool {
        true
    }

    fn fixed_random(mut values: std::vec::IntoIter<f64>) -> impl FnMut() -> f64 {
        move || values.next().unwrap_or(0.0)
    }

    #[test]
    fn online_key_is_provider_and_platform_id() {
        let online = Track {
            id: -7,
            online: Some(OnlineId { provider: "ytm".to_owned(), id: "abc".to_owned() }),
            ..Track::default()
        };
        assert_eq!(playback_song_key(&online), "online:ytm:abc");
        assert_eq!(playback_song_key(&track(3)), "local:3");
    }

    #[test]
    fn fingerprint_ignores_order_and_changes_with_membership() {
        let a = vec!["local:1".to_owned(), "local:2".to_owned()];
        let b = vec!["local:2".to_owned(), "local:1".to_owned()];
        let c = vec!["local:1".to_owned(), "local:3".to_owned()];
        assert_eq!(queue_fingerprint(&a), queue_fingerprint(&b));
        assert_ne!(queue_fingerprint(&a), queue_fingerprint(&c));
        assert_eq!(queue_fingerprint(&a), "2:a576d5c6");
        assert_ne!(
            queue_fingerprint(&["local:1".to_owned(), "local:2".to_owned(), "local:12".to_owned()]),
            queue_fingerprint(&["local:11".to_owned(), "local:2".to_owned(), "local:12".to_owned()]),
            "separator frames each key: [ab, c] never hashes like [a, bc]"
        );
    }

    #[test]
    fn order_hash_changes_when_order_changes() {
        let a = vec!["local:1".to_owned(), "local:2".to_owned()];
        let b = vec!["local:2".to_owned(), "local:1".to_owned()];
        assert_ne!(queue_order_hash(&a), queue_order_hash(&b));
        assert!(is_round_queue(Some(&ShuffleRoundState { fingerprint: String::new(), order_hash: queue_order_hash(&a), played: Vec::new() }), &a));
        assert!(!is_round_queue(None, &a));
    }

    #[test]
    fn shuffle_pins_current_and_puts_fresh_before_heard() {
        let songs: Vec<Track> = (1..=4).map(track).collect();
        let prior = ShuffleRoundState {
            fingerprint: queue_fingerprint(&keys(&songs)),
            order_hash: String::new(),
            played: vec!["local:2".to_owned(), "local:3".to_owned()],
        };
        let mut random = fixed_random(vec![0.1, 0.2, 0.3].into_iter());
        let result = shuffle_for_round(&songs, &key_of, 0, Some(&prior), &always, &mut random);
        assert_eq!(result.queue[0].id, 1, "pinned playing song first");
        assert_eq!(result.queue.len(), 4, "three rest songs plus the pinned one");
        let rest: Vec<i64> = result.queue[1..].iter().map(|song| song.id).collect();
        let fresh_positions: Vec<usize> = rest.iter().enumerate().filter(|(_, id)| **id == 4).map(|(i, _)| i).collect();
        let heard_positions: Vec<usize> = rest.iter().enumerate().filter(|(_, id)| **id == 2 || **id == 3).map(|(i, _)| i).collect();
        assert!(fresh_positions.iter().all(|fresh| heard_positions.iter().all(|heard| fresh < heard)), "fresh songs precede heard ones: {rest:?}");
        assert!(result.state.played.iter().any(|key| key == "local:1"), "pinned counts as heard");
        assert_eq!(result.state.order_hash, queue_order_hash(&keys(&result.queue)));
        assert!(!result.new_round);
    }

    #[test]
    fn shuffle_play_without_pins_and_list_loop_clears_a_complete_round() {
        let songs: Vec<Track> = (1..=3).map(track).collect();
        let all_played = ShuffleRoundState {
            fingerprint: queue_fingerprint(&keys(&songs)),
            order_hash: String::new(),
            played: keys(&songs),
        };
        let mut random = fixed_random(vec![0.0, 0.0].into_iter());
        let result = shuffle_for_round(&songs, &key_of, -1, Some(&all_played), &always, &mut random);
        assert!(result.new_round, "every counted song was heard");
        assert_eq!(result.queue.len(), 3);
        assert_eq!(result.state.played, Vec::<String>::new(), "a fresh round without a pinned song starts empty");
        let mut random = fixed_random(vec![0.0, 0.0].into_iter());
        let again = shuffle_for_round(&songs, &key_of, -1, Some(&all_played), &always, &mut random);
        assert_eq!(again.queue, result.queue, "fixed random sample yields a stable permutation");
    }

    #[test]
    fn different_batch_never_counts_the_old_played_set() {
        let songs: Vec<Track> = (1..=3).map(track).collect();
        let old: Vec<String> = vec!["local:9".to_owned(), "local:8".to_owned()];
        let stale = ShuffleRoundState {
            fingerprint: queue_fingerprint(&old),
            order_hash: queue_order_hash(&old),
            played: old.clone(),
        };
        let mut random = fixed_random(vec![0.5, 0.5].into_iter());
        let result = shuffle_for_round(&songs, &key_of, -1, Some(&stale), &always, &mut random);
        assert!(!result.new_round);
        assert_eq!(result.state.played, Vec::<String>::new());
    }

    #[test]
    fn unplayable_songs_do_not_hold_a_round_open() {
        let songs: Vec<Track> = (1..=3).map(track).collect();
        let counted = |track: &Track| track.id != 3;
        let prior = ShuffleRoundState {
            fingerprint: queue_fingerprint(&keys(&songs)),
            order_hash: queue_order_hash(&keys(&songs)),
            played: vec!["local:1".to_owned(), "local:2".to_owned()],
        };
        let mut random = fixed_random(vec![0.2].into_iter());
        let result = shuffle_for_round(&songs, &key_of, 0, Some(&prior), &counted, &mut random);
        assert!(result.new_round, "both playable songs were heard even though local:3 was not");
    }

    #[test]
    fn round_step_writes_played_and_only_reshuffles_complete_loop_all() {
        let songs: Vec<Track> = (1..=3).map(track).collect();
        let order = keys(&songs);
        let state = ShuffleRoundState {
            fingerprint: queue_fingerprint(&order),
            order_hash: queue_order_hash(&order),
            played: vec!["local:1".to_owned()],
        };
        assert_eq!(decide_round_step(Some(&state), &order, "local:2", &order, RoundLoopMode::All), RoundStep::Write(ShuffleRoundState { fingerprint: state.fingerprint.clone(), order_hash: state.order_hash.clone(), played: vec!["local:1".to_owned(), "local:2".to_owned()] }));
        assert_eq!(decide_round_step(Some(&state), &order, "local:1", &order, RoundLoopMode::All), RoundStep::None, "already heard writes nothing");
        let complete = ShuffleRoundState { played: vec!["local:1".to_owned(), "local:2".to_owned()], ..state.clone() };
        assert_eq!(decide_round_step(Some(&complete), &order, "local:3", &order, RoundLoopMode::All), RoundStep::Reshuffle);
        assert_eq!(decide_round_step(Some(&complete), &order, "local:3", &order, RoundLoopMode::Off), RoundStep::Write(ShuffleRoundState { played: vec!["local:1".to_owned(), "local:2".to_owned(), "local:3".to_owned()], ..complete.clone() }));
        assert_eq!(decide_round_step(Some(&complete), &order, "local:3", &order, RoundLoopMode::One), RoundStep::Write(ShuffleRoundState { played: vec!["local:1".to_owned(), "local:2".to_owned(), "local:3".to_owned()], ..complete.clone() }));
        let other_order = vec!["local:2".to_owned(), "local:1".to_owned(), "local:3".to_owned()];
        assert_eq!(decide_round_step(Some(&state), &other_order, "local:2", &other_order, RoundLoopMode::All), RoundStep::None, "a hand-reordered queue is no longer the remembered round");
        assert_eq!(decide_round_step(Some(&state), &order, "local:99", &order, RoundLoopMode::All), RoundStep::None, "current not in the batch");
    }

    #[test]
    fn single_playable_song_never_reshuffles_forever() {
        let songs: Vec<Track> = (1..=2).map(track).collect();
        let order = keys(&songs);
        let state = ShuffleRoundState {
            fingerprint: queue_fingerprint(&order),
            order_hash: queue_order_hash(&order),
            played: vec!["local:1".to_owned()],
        };
        let counted = vec!["local:1".to_owned(), "local:2".to_owned()];
        assert_eq!(
            decide_round_step(Some(&state), &order, "local:2", &counted, RoundLoopMode::All),
            RoundStep::Reshuffle,
            "hearing the last unplayed counted song completes the round under list loop"
        );
        assert_eq!(
            decide_round_step(Some(&state), &order, "local:2", &counted, RoundLoopMode::Off),
            RoundStep::Write(ShuffleRoundState { played: vec!["local:1".to_owned(), "local:2".to_owned()], ..state.clone() }),
            "without list loop the heard song is only written"
        );
        let single = vec!["local:2".to_owned()];
        let both = ShuffleRoundState { played: vec!["local:1".to_owned(), "local:2".to_owned()], ..state.clone() };
        assert_eq!(
            decide_round_step(Some(&both), &order, "local:2", &single, RoundLoopMode::All),
            RoundStep::None,
            "the complete round holds only the current song: no reshuffle, nothing new written"
        );
    }
}
