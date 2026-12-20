// Port of machi/cameraControls.ts — the camera/depth-of-field control definitions shared by the
// settings panel and the player-page viewfinder bar: aperture stop track conversion (the slider
// walks stops, not linear f-values), readout formatting. The observer-pattern UI stores of the
// original (shownScene.ts, degradeStatus.ts, cameraBar.ts) are not ported — the Rust view layer
// keeps single-runtime state locally instead.

use super::types::MACHI_APERTURE_STOPS;

/// The aperture slider opens rightward: track index 0 is f/16, the last is f/1.4.
pub const APERTURE_TRACK: [f64; 8] = {
    let mut reversed = [0.0; 8];
    let mut i = 0;
    while i < 8 {
        reversed[i] = MACHI_APERTURE_STOPS[7 - i];
        i += 1;
    }
    reversed
};

pub const MACHI_APERTURE_TRACK_MAX: usize = 7;

/// The aperture's track position: a value not on a stop snaps to the nearest stop — compared in
/// log space, since stops are a geometric series (one stop apart multiplies by √2).
pub fn machi_aperture_to_track(aperture: f64) -> usize {
    let mut best = 0usize;
    for (index, stop) in APERTURE_TRACK.iter().enumerate() {
        if (stop / aperture).ln().abs() < (APERTURE_TRACK[best] / aperture).ln().abs() {
            best = index;
        }
    }
    best
}

/// Track position → aperture (f value), clamped into the track.
pub fn machi_aperture_from_track(index: f64) -> f64 {
    let clamped = index.round().clamp(0.0, MACHI_APERTURE_TRACK_MAX as f64) as usize;
    APERTURE_TRACK[clamped]
}

/// The aperture readout: f/2.8.
pub fn aperture_readout(aperture: f64) -> String {
    format!("f/{aperture}")
}

/// A signed readout: +12°, −0.5 m — zero carries no sign.
pub fn signed_readout(value: f64, unit: &str, digits: usize) -> String {
    let text = format!("{:.*}", digits, value.abs());
    let sign = if text.parse::<f64>().unwrap_or(0.0) == 0.0 {
        ""
    } else if value > 0.0 {
        "+"
    } else {
        "−"
    };
    format!("{sign}{text}{unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aperture_track_is_reversed_stops() {
        assert_eq!(APERTURE_TRACK[0], 16.0, "leftmost is the smallest aperture");
        assert_eq!(APERTURE_TRACK[7], 1.4, "rightmost is wide open");
    }

    #[test]
    fn aperture_to_track_snaps_nearest_in_log_space() {
        assert_eq!(machi_aperture_to_track(8.0), 2, "f/8 is exactly on track index 2");
        assert_eq!(machi_aperture_to_track(1.4), 7);
        // f/6 is closer to f/5.6 than f/8 geometrically: log(6/5.6)=0.069 vs log(8/6)=0.288.
        assert_eq!(machi_aperture_to_track(6.0), 3, "snaps to f/5.6");
        assert_eq!(machi_aperture_to_track(7.9), 2, "just under f/8 still f/8");
    }

    #[test]
    fn aperture_round_trip() {
        for stop in MACHI_APERTURE_STOPS {
            let track = machi_aperture_to_track(stop);
            assert_eq!(machi_aperture_from_track(track as f64), stop);
        }
    }

    #[test]
    fn from_track_clamps() {
        assert_eq!(machi_aperture_from_track(-3.0), 16.0);
        assert_eq!(machi_aperture_from_track(99.0), 1.4);
    }

    #[test]
    fn signed_readout_format() {
        assert_eq!(signed_readout(12.0, "°", 0), "+12°");
        assert_eq!(signed_readout(-0.5, " m", 1), "−0.5 m");
        assert_eq!(signed_readout(0.0, "°", 0), "0°", "zero carries no sign");
    }
}
