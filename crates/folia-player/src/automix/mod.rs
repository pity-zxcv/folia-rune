pub mod chooser;
pub mod curves;
pub mod engine;
pub mod expansion;
pub mod handoff;
pub mod musical_time;
pub mod planner;
pub mod profile;
pub mod soft_limit;
pub mod stem_gesture;
pub mod stem_voice;

pub use chooser::{BlendShapeRequest, KeyRelation, StyledBlend, TransitionStyle, choose_transition_style, shape_blend};
pub use curves::{
    BlendShape, BlendShapeInput, GainCurves, build_band_curves, build_crossfade_curves, crossover_for,
    plan_blend_shape, tone_tilt, trim_for_balance,
};
pub use musical_time::{TempoMatch, TempoRelation, quantise_to_music, settled_bpm, tempo_match};
pub use planner::{
    TransitionKind, TransitionPlan, TransitionTrack, ends_of, plan_crossfade, plan_for_mode, plan_transition,
    resolve_overlap,
};
pub use profile::{KeyEstimate, TrackProfile};

use folia_core::{AutomixSettings, Track};

pub const SILENCE_PEAK: f32 = 0.00316;
pub const SILENT_TAIL_MS: u64 = 1500;
pub const SILENT_TAIL_WINDOW_MS: u64 = 20_000;
pub const SKIP_LEAD_MS: u64 = 5000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundaryDecision {
    pub crossfade_seconds: f64,
    pub album_gapless: bool,
}

pub fn decide_boundary(settings: AutomixSettings, current: &Track, next: &Track, same_slot: bool) -> BoundaryDecision {
    let settings = settings.normalized();
    let album_gapless = same_album_sequence(current, next);
    if !settings.enabled || same_slot || album_gapless {
        return BoundaryDecision { crossfade_seconds: 0.0, album_gapless };
    }
    BoundaryDecision { crossfade_seconds: f64::from(settings.duration_seconds), album_gapless }
}

fn same_album_sequence(current: &Track, next: &Track) -> bool {
    if !same_album(current, next) {
        return false;
    }
    match (current.track_no, next.track_no) {
        (Some(a), Some(b)) => {
            if let (Some(da), Some(db)) = (current.disc_no, next.disc_no)
                && da != db
            {
                return db == da + 1 && b == 1;
            }
            b == a + 1
        }
        _ => true,
    }
}

fn same_album(current: &Track, next: &Track) -> bool {
    let current_id = current.online_info.as_ref().map(|info| info.album_id.trim()).filter(|id| !id.is_empty());
    let next_id = next.online_info.as_ref().map(|info| info.album_id.trim()).filter(|id| !id.is_empty());
    if let (Some(a), Some(b)) = (current_id, next_id) {
        return a == b;
    }
    let Some(a) = normalized(current.album.as_deref()) else { return false };
    let Some(b) = normalized(next.album.as_deref()) else { return false };
    if a != b {
        return false;
    }
    match (normalized(current.album_artist.as_deref()), normalized(next.album_artist.as_deref())) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn normalized(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    (!value.is_empty()).then(|| value.to_lowercase())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailPlan {
    Wait,
    Gapless,
    Crossfade { frames: u64, silent_end: bool },
}

pub fn tail_plan(rate: u32, remaining_frames: u64, requested_frames: u64, silent_run_frames: u64) -> TailPlan {
    if rate == 0 || remaining_frames == 0 {
        return TailPlan::Gapless;
    }
    let rate = u64::from(rate);
    let silent_tail = SILENT_TAIL_MS * rate / 1000;
    let silent_window = SILENT_TAIL_WINDOW_MS * rate / 1000;
    if silent_run_frames >= silent_tail && remaining_frames <= silent_window {
        let frames = remaining_frames.min(rate / 2);
        return if frames == 0 { TailPlan::Gapless } else { TailPlan::Crossfade { frames, silent_end: true } };
    }
    if remaining_frames > requested_frames {
        return TailPlan::Wait;
    }
    if remaining_frames < rate / 5 {
        return TailPlan::Gapless;
    }
    TailPlan::Crossfade { frames: remaining_frames, silent_end: false }
}

pub fn incoming_ready(available_frames: usize, capacity_frames: usize, decoder_done: bool, rate: u32) -> bool {
    decoder_done || available_frames >= (capacity_frames / 2).min(usize::try_from(rate / 4).unwrap_or(usize::MAX))
}

pub fn equal_power_in(progress: f64) -> f32 {
    (progress.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).sin() as f32
}

pub fn equal_power_out(progress: f64) -> f32 {
    (progress.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).cos() as f32
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

#[derive(Debug, Clone)]
pub struct LeadSkipper {
    max_frames: usize,
    skipped_frames: usize,
    done: bool,
}

impl LeadSkipper {
    pub fn new(rate: u32) -> Self {
        Self { max_frames: (SKIP_LEAD_MS * u64::from(rate) / 1000) as usize, skipped_frames: 0, done: false }
    }

    pub fn skipped_frames(&self) -> usize {
        self.skipped_frames
    }

    pub fn drop_samples(&mut self, samples: &[f32], channels: usize) -> usize {
        if self.done || channels == 0 {
            return 0;
        }
        let frames = samples.len() / channels;
        let mut silent_frames = 0;
        for frame in samples.chunks_exact(channels).take(frames) {
            if frame.iter().any(|sample| sample.abs() >= SILENCE_PEAK) {
                break;
            }
            silent_frames += 1;
        }
        let remaining = self.max_frames.saturating_sub(self.skipped_frames);
        let dropped = silent_frames.min(remaining);
        self.skipped_frames += dropped;
        if dropped < silent_frames || self.skipped_frames >= self.max_frames {
            self.done = true;
        }
        if silent_frames < frames {
            self.done = true;
        }
        dropped * channels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(album: &str, album_artist: &str, track_no: Option<u32>) -> Track {
        Track {
            album: Some(album.to_owned()),
            album_artist: Some(album_artist.to_owned()),
            track_no,
            ..Track::default()
        }
    }

    fn enabled() -> AutomixSettings {
        AutomixSettings { enabled: true, duration_seconds: 6.0 }
    }

    #[test]
    fn same_album_sequence_stays_gapless() {
        let a = track("Album", "Artist", Some(3));
        let b = track("Album", "Artist", Some(4));
        let decision = decide_boundary(enabled(), &a, &b, false);
        assert_eq!(decision.crossfade_seconds, 0.0);
        assert!(decision.album_gapless);
    }

    #[test]
    fn same_album_out_of_sequence_crossfades() {
        let a = track("Album", "Artist", Some(4));
        let b = track("Album", "Artist", Some(2));
        let decision = decide_boundary(enabled(), &a, &b, false);
        assert_eq!(decision.crossfade_seconds, 6.0);
    }

    #[test]
    fn different_album_crossfades_for_manual_duration() {
        let a = track("One", "Artist", Some(1));
        let b = track("Two", "Artist", Some(1));
        let settings = AutomixSettings { enabled: true, duration_seconds: 8.0 };
        assert_eq!(decide_boundary(settings, &a, &b, false).crossfade_seconds, 8.0);
    }

    #[test]
    fn disabled_or_same_slot_stays_gapless() {
        let a = track("One", "Artist", Some(1));
        let b = track("Two", "Artist", Some(1));
        assert_eq!(decide_boundary(AutomixSettings::default(), &a, &b, false).crossfade_seconds, 0.0);
        assert_eq!(decide_boundary(enabled(), &a, &b, true).crossfade_seconds, 0.0);
    }

    #[test]
    fn tail_waits_until_requested_length_remains() {
        let rate = 48_000;
        assert_eq!(tail_plan(rate, 6 * rate as u64 + 1, 6 * rate as u64, 0), TailPlan::Wait);
        assert_eq!(
            tail_plan(rate, 6 * rate as u64, 6 * rate as u64, 0),
            TailPlan::Crossfade { frames: 6 * rate as u64, silent_end: false }
        );
    }

    #[test]
    fn tail_too_late_is_gapless() {
        let rate = 48_000;
        assert_eq!(tail_plan(rate, rate as u64 / 5 - 1, 6 * rate as u64, 0), TailPlan::Gapless);
    }

    #[test]
    fn silent_tail_starts_early_with_a_short_fade() {
        let rate = 48_000;
        let silent = 1500 * rate as u64 / 1000;
        let remaining = 10 * rate as u64;
        assert_eq!(
            tail_plan(rate, remaining, 6 * rate as u64, silent),
            TailPlan::Crossfade { frames: rate as u64 / 2, silent_end: true }
        );
    }

    #[test]
    fn equal_power_curves_cross_at_half() {
        let input = equal_power_in(0.5);
        let output = equal_power_out(0.5);
        assert!((input - output).abs() < 0.000_1);
        assert!((input.powi(2) + output.powi(2) - 1.0).abs() < 0.000_1);
        assert_eq!(equal_power_in(0.0), 0.0);
        assert!(equal_power_out(1.0).abs() < 0.000_001);
    }

    #[test]
    fn leading_silence_is_dropped_until_first_sound() {
        let mut skipper = LeadSkipper::new(10);
        let quiet = [0.0f32; 20];
        assert_eq!(skipper.drop_samples(&quiet, 2), 20);
        let mut sound = [0.0f32; 20];
        sound[6] = 0.01;
        assert_eq!(skipper.drop_samples(&sound, 2), 6);
    }

    #[test]
    fn leading_skip_is_capped() {
        let mut skipper = LeadSkipper::new(10);
        let quiet = [0.0f32; 200];
        assert_eq!(skipper.drop_samples(&quiet, 2), 100);
        assert_eq!(skipper.drop_samples(&quiet, 2), 0);
    }

    #[test]
    fn incoming_readiness_matches_prefill_rule() {
        assert!(incoming_ready(1000, 2000, false, 48_000));
        assert!(!incoming_ready(999, 2000, false, 48_000));
        assert!(incoming_ready(0, 2000, true, 48_000));
    }
}
