// Musical-time arithmetic: beats, bars, phrases and the tempo relation between two tracks.

pub const BEATS_PER_BAR: f64 = 4.0;
pub const BEATS_PER_PHRASE: f64 = BEATS_PER_BAR * 4.0;
pub const RAW_RATE_LIMIT: f64 = 0.0594;
const LOCKED_DEVIATION: f64 = 0.015;
const STRETCH_LIMIT: f64 = 0.12;
const DRIFT_LIMIT: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoRelation {
    Locked,
    Near,
    Stretchable,
    Drifting,
    Far,
    Unknown,
}

impl TempoRelation {
    pub fn length_scale(self) -> f64 {
        match self {
            Self::Locked => 1.3,
            Self::Near => 1.2,
            Self::Stretchable => 1.1,
            Self::Drifting => 0.6,
            Self::Far => 0.5,
            Self::Unknown => 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoMatch {
    pub relation: TempoRelation,
    /// Rate the outgoing deck should run at to meet the incoming one.
    pub stretch: f64,
    /// Octave-folded incoming/outgoing ratio.
    pub ratio: f64,
}

/// Half time and double time are the same pulse counted two ways.
pub fn fold_ratio(ratio: f64) -> f64 {
    let mut folded = ratio;
    while folded > 2f64.sqrt() {
        folded /= 2.0;
    }
    while folded < 1.0 / 2f64.sqrt() {
        folded *= 2.0;
    }
    folded
}

pub fn tempo_match(from_bpm: Option<f64>, to_bpm: Option<f64>) -> TempoMatch {
    let (Some(from), Some(to)) = (from_bpm, to_bpm) else {
        return TempoMatch { relation: TempoRelation::Unknown, stretch: 1.0, ratio: 1.0 };
    };
    if !(from > 0.0 && to > 0.0 && from.is_finite() && to.is_finite()) {
        return TempoMatch { relation: TempoRelation::Unknown, stretch: 1.0, ratio: 1.0 };
    }
    let ratio = fold_ratio(to / from);
    let deviation = (ratio - 1.0).abs();
    let (relation, stretch) = if deviation < LOCKED_DEVIATION {
        (TempoRelation::Locked, 1.0)
    } else if deviation <= RAW_RATE_LIMIT {
        (TempoRelation::Near, ratio)
    } else if deviation <= STRETCH_LIMIT {
        (TempoRelation::Stretchable, ratio)
    } else if deviation <= DRIFT_LIMIT {
        (TempoRelation::Drifting, 1.0)
    } else {
        (TempoRelation::Far, 1.0)
    };
    TempoMatch { relation, stretch, ratio }
}

/// The tempo of the end, or none when whole-track and outro measurements disagree.
pub fn settled_bpm(whole: Option<f64>, outro: Option<f64>) -> Option<f64> {
    let whole = whole.filter(|bpm| bpm.is_finite() && *bpm > 0.0);
    let outro = outro.filter(|bpm| bpm.is_finite() && *bpm > 0.0);
    match (whole, outro) {
        (Some(whole), Some(outro)) => {
            let folded = fold_ratio(outro / whole);
            if (folded - 1.0).abs() > RAW_RATE_LIMIT { None } else { Some(whole * folded) }
        }
        (Some(whole), None) => Some(whole),
        (None, Some(outro)) => Some(outro),
        (None, None) => None,
    }
}

/// Rounds a length to the largest whole musical unit that fits.
pub fn quantise_to_music(seconds: f64, beat_sec: Option<f64>, max_seconds: f64) -> f64 {
    let Some(beat_sec) = beat_sec.filter(|beat| beat.is_finite() && *beat > 0.0) else {
        return seconds.min(max_seconds);
    };
    let unit_for = |beats: f64| {
        if beats >= BEATS_PER_PHRASE {
            BEATS_PER_PHRASE
        } else if beats >= BEATS_PER_BAR {
            BEATS_PER_BAR
        } else {
            1.0
        }
    };
    let wanted = seconds / beat_sec;
    let mut unit = unit_for(wanted);
    let mut beats = (wanted / unit).round() * unit;
    while beats * beat_sec > max_seconds && beats > 1.0 {
        let next = unit_for(beats - unit);
        if next < unit {
            unit = next;
        }
        beats = (beats - unit).max(1.0);
    }
    beats.max(1.0) * beat_sec
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub offset: f64,
    pub period: f64,
}

/// The bar grid of a track, from its beat grid and where its downbeat falls.
pub fn bar_grid(bpm: Option<f64>, downbeat_offset: Option<f64>, beats_per_bar: f64) -> Option<Grid> {
    let bpm = bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0)?;
    let downbeat = downbeat_offset?;
    if !(beats_per_bar.is_finite() && beats_per_bar > 0.0) {
        return None;
    }
    let period = (60.0 / bpm) * beats_per_bar;
    Some(Grid { offset: downbeat.rem_euclid(period), period })
}

/// Moves a moment onto the nearest grid line if one is close enough.
pub fn snap_to_grid(seconds: f64, grid: Option<Grid>, tolerance_sec: f64) -> f64 {
    let Some(grid) = grid.filter(|grid| grid.period > 0.0) else { return seconds };
    if !(tolerance_sec > 0.0) {
        return seconds;
    }
    let line = grid.offset + ((seconds - grid.offset) / grid.period).round() * grid.period;
    if (line - seconds).abs() <= tolerance_sec && line > 0.0 { line } else { seconds }
}

/// Where the incoming track has to start for its grid to land on the outgoing track's phase.
pub fn align_entry(earliest: f64, incoming: Option<Grid>, outgoing_bar_phase: Option<f64>) -> f64 {
    let (Some(incoming), Some(outgoing_bar_phase)) = (incoming, outgoing_bar_phase) else { return earliest };
    if !(incoming.period > 0.0) {
        return earliest;
    }
    let bars_in = ((earliest - incoming.offset) / incoming.period).ceil();
    let line = incoming.offset + bars_in.max(0.0) * incoming.period;
    let entry = line - outgoing_bar_phase;
    if entry >= earliest { entry } else { entry + incoming.period }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_octaves_fold_before_grading() {
        let same = tempo_match(Some(90.0), Some(180.0));
        assert_eq!(same.relation, TempoRelation::Locked);
        assert!((same.ratio - 1.0).abs() < 1e-9);
        assert_eq!(tempo_match(Some(100.0), Some(130.0)).relation, TempoRelation::Far);
        assert_eq!(tempo_match(Some(100.0), Some(110.0)).relation, TempoRelation::Stretchable);
    }

    #[test]
    fn quantise_steps_down_to_whole_units() {
        let beat = Some(0.5);
        assert!((quantise_to_music(9.3, beat, 20.0) - 8.0).abs() < 1e-9);
        assert!((quantise_to_music(6.4, beat, 20.0) - 6.0).abs() < 1e-9);
        assert!((quantise_to_music(1.7, beat, 20.0) - 1.5).abs() < 1e-9);
        assert!((quantise_to_music(1.7, beat, 1.2) - 1.0).abs() < 1e-9);
        assert!((quantise_to_music(6.4, None, 20.0) - 6.4).abs() < 1e-9);
    }
}
