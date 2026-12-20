//! The host half of upstream's volume balance (智能平衡): records, per-play
//! tracking and the gain decisions of `balancePlay.ts`, adapted to the rust
//! player's single decode chain. Upstream meters and writes one deck per
//! song because its automix graph is two `<audio>` decks; the rust player
//! blends inside one chain, so the deck-switching logic (`away`/`parked`)
//! has no counterpart — documented adaptation, everything else is the
//! upstream semantics: readings tier most-trusted-first, one move per play,
//! whole plays are learned.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use folia_player::balance::{
    BrokenPlay, Choice, Inputs, MeteredPlay, Move, MoveQuestion, WholePlayQuestion, choose_balance,
    plan_balance_move, typical_gain_db, why_not_whole_play,
};

/// `MAX_RECORDS` of upstream's balanceRecords.
const MAX_RECORDS: usize = 200;
/// `TYPICAL_SIZE` — the typical level medians over this many whole readings.
const TYPICAL_SIZE: usize = 20;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct StoredRecord {
    loudness: f64,
    peak: Option<f64>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Stored {
    records: HashMap<String, StoredRecord>,
    typical: Vec<f64>,
}

/// The persisted learnings: one loudness measurement per song keyed by its
/// path (upstream keys by the playback analysis key, which for local files is
/// the same identity), plus the rolling typical level. Upstream stores in its
/// cache database; a JSON document in the data directory carries the same
/// facts here — documented storage adaptation, identical semantics.
pub struct Records {
    stored: Stored,
    /// Insertion order for the cap, oldest first.
    order: Vec<String>,
    path: PathBuf,
    dirty: bool,
}

impl Records {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("volume_balance.json");
        let stored = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Stored>(&text).ok())
            .unwrap_or_default();
        let order = stored.records.keys().cloned().collect();
        Self { stored, order, path, dirty: false }
    }

    /// `noteWholeReading` — a song just measured as a whole play. The typical
    /// list takes every whole reading; the song's own record keeps it.
    pub fn note_whole_reading(&mut self, key: &str, loudness: f64, peak: Option<f64>) {
        self.stored.typical.push(loudness);
        if self.stored.typical.len() > TYPICAL_SIZE {
            self.stored.typical.remove(0);
        }
        self.stored.records.insert(key.to_owned(), StoredRecord { loudness, peak });
        self.order.retain(|existing| existing != key);
        self.order.push(key.to_owned());
        while self.order.len() > MAX_RECORDS {
            let oldest = self.order.remove(0);
            self.stored.records.remove(&oldest);
        }
        self.dirty = true;
    }

    pub fn played(&self, key: &str) -> Option<folia_player::balance::MeasuredLoudness> {
        self.stored.records.get(key).map(|record| folia_player::balance::MeasuredLoudness {
            loudness: record.loudness,
            peak: record.peak,
        })
    }

    /// `typicalGainDb` over the rolling list.
    pub fn typical_db(&self) -> f64 {
        typical_gain_db(&self.stored.typical)
    }

    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        if let Ok(text) = serde_json::to_string(&self.stored) {
            let temporary = self.path.with_extension("json.tmp");
            if std::fs::write(&temporary, text).is_ok() {
                let _ = std::fs::rename(&temporary, &self.path);
            }
        }
        self.dirty = false;
    }
}

/// One play's tracking — upstream `balancePlay`'s Play plus the meter's
/// media-clock bookkeeping the rust host drives off the player status.
pub struct Play {
    pub key: String,
    /// Seconds sounded, growing only — upstream `sec`.
    pub sec: f64,
    /// Media seconds the hearing covered — the meter's `heardSec`.
    pub heard: f64,
    /// Where the hearing started and ended on the media clock.
    pub from: f64,
    pub to: f64,
    /// What stopped this being a whole play, if anything did.
    pub broken: Option<BrokenPlay>,
    pub applied_db: Option<f64>,
    pub moved: bool,
    started: bool,
    /// The position of the last look, for media-clock advancement.
    position: Option<f64>,
    playing: bool,
    /// The song's length as the player reported it during the play — the
    /// whole-play question is asked after the next song is already on the
    /// clock, so the play carries its own.
    pub duration: Option<f64>,
}

impl Play {
    pub fn fresh(key: String) -> Self {
        Self {
            key,
            sec: 0.0,
            heard: 0.0,
            from: 0.0,
            to: 0.0,
            broken: None,
            applied_db: None,
            moved: false,
            started: false,
            position: None,
            playing: false,
            duration: None,
        }
    }

    /// One pump's media-clock advancement — the tick arithmetic of upstream's
    /// meter: forward movement counts into the hearing; a pause is upstream's
    /// `broken` (its 'gap'), and a jump wider than a frame's progress is a
    /// seek, which upstream's whole-play rules reject on their own evidence.
    pub fn advance(&mut self, position: f64, playing: bool) {
        if playing && self.playing {
            if let Some(before) = self.position {
                let delta = position - before;
                // A frame of playback never moves the clock by more than a
                // second; anything beyond is a seek, backward jumps included.
                if delta > 1.0 || delta < -0.5 {
                    if self.broken.is_none() {
                        self.broken = Some(BrokenPlay::Seek);
                    }
                } else if delta > 0.0 {
                    self.heard += delta;
                    self.sec += delta;
                    self.to = position;
                    if !self.started {
                        self.from = position - delta;
                        self.started = true;
                    }
                }
            }
        } else if self.playing && !playing && self.heard > 0.0 && self.broken.is_none() {
            // Pausing mid-play gaps the hearing, exactly as upstream's broken.
            self.broken = Some(BrokenPlay::Gap);
        }
        self.position = Some(position);
        self.playing = playing;
    }

    /// The play in the shape the whole-play question is asked about, with the
    /// meter's own loudness and peak.
    pub fn metered(&self, loudness: f64, peak: f64) -> MeteredPlay {
        MeteredPlay {
            loudness,
            peak,
            heard_sec: self.heard,
            from_sec: self.from,
            to_sec: self.to,
            broken: self.broken,
        }
    }

    /// `whyNotWholePlay` for this play — `None` when it heard the song whole.
    pub fn why_not_whole(&self, loudness: f64, peak: f64, duration: f64) -> Option<String> {
        why_not_whole_play(
            &self.metered(loudness, peak),
            &WholePlayQuestion { duration, lead_in_sec: None, clip: None },
        )
    }
}

/// The decision inputs of one pump, gathered by the engine which owns the
/// profile cache and the metadata.
pub struct BalanceContext {
    pub key: String,
    /// Tag gain of the file as its ReplayGain metadata carries it.
    pub tag: Option<(f64, Option<f64>)>,
    /// Whole-track program loudness from the analysis cache, and its peak.
    pub profile: Option<(f64, Option<f64>)>,
    /// A partial profile's program loudness — the head reading.
    pub head: Option<f64>,
    pub live: Option<f64>,
    /// A blend is audible: moves are the gentle ones.
    pub transition_audible: bool,
}

/// Works out the balance for the current play and applies it through the
/// player's loudness gain — the one gain stage upstream's replayGain node
/// maps to in the rust chain. Returns what the play is on.
pub fn apply(
    play: &mut Play,
    records: &mut Records,
    context: &BalanceContext,
    player: &folia_player::Player,
) -> Option<(f64, bool)> {
    let inputs = Inputs {
        file: None,
        played: records.played(&context.key),
        profile: context.profile.map(|(loudness, peak)| folia_player::balance::MeasuredLoudness { loudness, peak }),
        tag: context.tag,
        head: context.head,
        platform_db: None,
        live: context.live,
        typical_db: records.typical_db(),
    };
    let choice: Choice = choose_balance(&inputs);
    let next_db = choice.effective_gain_db;
    match play.applied_db {
        None => {
            player.set_loudness_gain_db(next_db as f32);
            play.applied_db = Some(next_db);
            Some((next_db, choice.estimated))
        }
        Some(current_db) => {
            match plan_balance_move(&MoveQuestion {
                play_sec: play.sec,
                moved: play.moved,
                current_db,
                next_db,
                blend_audible: context.transition_audible,
            }) {
                Some(Move::Set) => {
                    player.set_loudness_gain_db(next_db as f32);
                    play.applied_db = Some(next_db);
                }
                Some(Move::Ramp(_)) => {
                    // The player's loudness stage ramps every retarget over
                    // its fixed window; upstream's longer ramps are the one
                    // shape the single control cannot express — documented.
                    player.set_loudness_gain_db(next_db as f32);
                    play.applied_db = Some(next_db);
                    play.moved = true;
                }
                Some(Move::Hold) | None => {}
            }
            play.applied_db.map(|gain| (gain, choice.estimated))
        }
    }
}
