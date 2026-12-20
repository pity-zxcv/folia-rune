// ReplayGain tag selection and conversion for per-track loudness normalization.

use folia_core::ReplayGain;

/// The user's loudness normalization choice. `Auto` currently follows the track gain, matching the
/// behaviour the player already had when normalization was applied as one global volume change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NormalizationMode {
    #[default]
    Off,
    Auto,
    Track,
    Album,
}

/// The linear gain a lane applies for `mode`, or 1.0 when the selected tag is absent or implausible.
/// As in ShadeTube's reader, gains outside ±64 dB are treated as corrupt metadata rather than audio
/// that should become effectively silent or extremely hot.
pub fn target_gain(mode: NormalizationMode, replay_gain: Option<ReplayGain>) -> f32 {
    let Some(replay_gain) = replay_gain else { return 1.0 };
    let db = match mode {
        NormalizationMode::Off => return 1.0,
        NormalizationMode::Auto | NormalizationMode::Track => replay_gain.gain_db(false),
        NormalizationMode::Album => replay_gain.gain_db(true),
    };
    let Some(db) = db.filter(|db| db.is_finite() && db.abs() <= 64.0) else { return 1.0 };
    // Upstream calculateReplayGain's clip prevention: a positive gain is cut
    // to what the peak leaves room for. The tag peak is read as dB and turned
    // linear (`10^(raw/20)`), then `clipSafeGainDb = -20*log10(peak)` — the
    // conversion cancels algebraically, but the chain is kept verbatim.
    let effective = if db > 0.0 {
        match replay_gain.peak(mode == NormalizationMode::Album) {
            Some(raw) if raw.is_finite() => {
                let linear = 10f32.powf(raw / 20.0);
                if linear > 0.0 { db.min(-20.0 * linear.log10()) } else { db }
            }
            _ => db,
        }
    } else {
        db
    };
    10f32.powf(effective / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_modes_select_the_requested_tag() {
        let gain = Some(ReplayGain { track_db: Some(-6.0), album_db: Some(-2.0), track_peak: None, album_peak: None });
        assert!((target_gain(NormalizationMode::Track, gain) - 10f32.powf(-6.0 / 20.0)).abs() < 1e-6);
        assert!((target_gain(NormalizationMode::Auto, gain) - 10f32.powf(-6.0 / 20.0)).abs() < 1e-6);
        assert!((target_gain(NormalizationMode::Album, gain) - 10f32.powf(-2.0 / 20.0)).abs() < 1e-6);
        assert_eq!(target_gain(NormalizationMode::Off, gain), 1.0);
    }

    #[test]
    fn album_gain_falls_back_to_track_gain() {
        let gain = Some(ReplayGain { track_db: Some(-6.0), album_db: None, track_peak: None, album_peak: None });
        assert!((target_gain(NormalizationMode::Album, gain) - 10f32.powf(-6.0 / 20.0)).abs() < 1e-6);
    }

    #[test]
    fn positive_gain_is_clip_prevented_by_the_peak() {
        // Upstream calculateReplayGain: raw peak 1.0 (as written) reads as 1dB
        // -> linear 10^0.05 -> clipSafe = -1dB, cutting the +4dB gain to -1dB.
        let gain = Some(ReplayGain {
            track_db: Some(4.0),
            album_db: None,
            track_peak: Some(1.0),
            album_peak: None,
        });
        let expected = 10f32.powf(-1.0 / 20.0);
        assert!((target_gain(NormalizationMode::Track, gain) - expected).abs() < 1e-6);
        // A negative gain is never clipped, and a missing peak leaves positive
        // gain alone — upstream `peak === undefined` skips the clamp entirely.
        let negative = Some(ReplayGain {
            track_db: Some(-4.0),
            album_db: None,
            track_peak: Some(1.0),
            album_peak: None,
        });
        assert!((target_gain(NormalizationMode::Track, negative) - 10f32.powf(-4.0 / 20.0)).abs() < 1e-6);
        let no_peak = Some(ReplayGain { track_db: Some(4.0), album_db: None, track_peak: None, album_peak: None });
        assert!((target_gain(NormalizationMode::Track, no_peak) - 10f32.powf(4.0 / 20.0)).abs() < 1e-6);
    }

    #[test]
    fn missing_or_implausible_gain_is_neutral() {
        assert_eq!(target_gain(NormalizationMode::Track, None), 1.0);
        let missing = Some(ReplayGain { track_db: None, album_db: None, track_peak: None, album_peak: None });
        assert_eq!(target_gain(NormalizationMode::Track, missing), 1.0);
        let corrupt = Some(ReplayGain { track_db: Some(80.0), album_db: None, track_peak: None, album_peak: None });
        assert_eq!(target_gain(NormalizationMode::Track, corrupt), 1.0);
    }
}
