use crate::{PersonalFmRequestOptions, PersonalFmSelection, fm_needs_top_up_at, queue_index_of};
use folia_core::{get_online_provider_id_for_song, get_playback_song_key, is_same_playback_song};
use serde_json::Value;
use std::collections::HashSet;

pub fn fresh_fm_songs(queue: &[Value], batch: &[Value]) -> Vec<Value> {
    let mut seen = queue.iter().map(get_playback_song_key).collect::<HashSet<_>>();
    batch
        .iter()
        .filter(|song| {
            let key = get_playback_song_key(song);
            seen.insert(key)
        })
        .cloned()
        .collect()
}

pub fn fm_lookahead_wanted(is_fm_mode: bool, queue: &[Value], current_song: Option<&Value>) -> bool {
    if !is_fm_mode || current_song.is_none() {
        return false;
    }
    let index = queue_index_of(queue, current_song);
    index >= 0 && fm_needs_top_up_at(queue.len(), index)
}

#[derive(Clone, Debug)]
pub struct PersonalFmTopUpStart {
    pub from_song: Value,
    pub request_options: Option<PersonalFmRequestOptions>,
    writes_at_start: u64,
    starts_at_start: u64,
    endings_at_start: u64,
    selection_at_start: PersonalFmSelection,
    station_at_start: Option<PersonalFmRequestOptions>,
}

pub fn begin_personal_fm_top_up(
    from_song: &Value,
    writes_now: u64,
    starts_now: u64,
    endings_now: u64,
    selection: PersonalFmSelection,
    station: Option<PersonalFmRequestOptions>,
) -> PersonalFmTopUpStart {
    PersonalFmTopUpStart {
        from_song: from_song.clone(),
        request_options: station.clone(),
        writes_at_start: writes_now,
        starts_at_start: starts_now,
        endings_at_start: endings_now,
        selection_at_start: selection,
        station_at_start: station,
    }
}

#[derive(Clone, Debug)]
pub struct PersonalFmTopUpLiveState {
    pub is_fm_mode: bool,
    pub current_song: Option<Value>,
    pub play_queue: Vec<Value>,
    pub writes_now: u64,
    pub starts_now: u64,
    pub endings_now: u64,
    pub selection_now: PersonalFmSelection,
    pub station_now: Option<PersonalFmRequestOptions>,
}

pub enum PersonalFmTopUpResolution {
    Dropped,
    Append { appended_count: usize, queue: Vec<Value> },
}

fn same_station(left: Option<&PersonalFmRequestOptions>, right: Option<&PersonalFmRequestOptions>) -> bool {
    left.map(|options| options.station.as_deref()) == right.map(|options| options.station.as_deref())
        && left.map(|options| options.mode.as_str()) == right.map(|options| options.mode.as_str())
        && left.map(|options| options.submode.as_deref()) == right.map(|options| options.submode.as_deref())
}

pub fn resolve_personal_fm_top_up(
    start: PersonalFmTopUpStart,
    live: PersonalFmTopUpLiveState,
    batch: Result<Vec<Value>, ()>,
) -> PersonalFmTopUpResolution {
    let Ok(batch) = batch else { return PersonalFmTopUpResolution::Dropped };
    if !live.is_fm_mode
        || live.writes_now != start.writes_at_start
        || live.starts_now != start.starts_at_start
        || live.endings_now != start.endings_at_start
        || live.current_song.is_none()
        || !is_same_playback_song(live.current_song.as_ref(), Some(&start.from_song))
        || start.selection_at_start.mode != live.selection_now.mode
        || start.selection_at_start.scene != live.selection_now.scene
        || !same_station(start.station_at_start.as_ref(), live.station_now.as_ref())
    {
        return PersonalFmTopUpResolution::Dropped;
    }
    let fresh = fresh_fm_songs(&live.play_queue, &batch);
    if fresh.is_empty() {
        return PersonalFmTopUpResolution::Append { appended_count: 0, queue: live.play_queue };
    }
    let appended_count = fresh.len();
    let mut queue = live.play_queue;
    queue.extend(fresh);
    PersonalFmTopUpResolution::Append { appended_count, queue }
}

pub struct PersonalFmLookaheadController {
    tried_key: Option<String>,
    in_flight: bool,
}

impl Default for PersonalFmLookaheadController {
    fn default() -> Self {
        Self::new()
    }
}

impl PersonalFmLookaheadController {
    pub fn new() -> Self {
        Self { tried_key: None, in_flight: false }
    }

    pub fn apply_effect(
        &mut self,
        stage_active: bool,
        is_fm_mode: bool,
        queue: &[Value],
        current_song: Option<&Value>,
    ) -> Option<Value> {
        if stage_active || self.in_flight || current_song.is_none() {
            return None;
        }
        if !fm_lookahead_wanted(is_fm_mode, queue, current_song) {
            return None;
        }
        let song = current_song.unwrap().clone();
        let key = get_playback_song_key(&song);
        if self.tried_key.as_deref() == Some(key.as_str()) {
            return None;
        }
        self.tried_key = Some(key);
        self.in_flight = true;
        Some(song)
    }

    pub fn finish(&mut self) {
        self.in_flight = false;
    }
}

pub fn provider_id_for_top_up(song: &Value) -> Option<String> {
    get_online_provider_id_for_song(song)
}
