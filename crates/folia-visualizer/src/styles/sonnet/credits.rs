// Original sonnetCredits.ts: the deterministic end-credits sequence after the final lyric —
// the scene defocuses (alpha out, blur up to 18px) while the poster rises in with a slight
// scale-up, staggered by 0.38s. The poster itself is a fixed print-like layout: accent bar,
// hairlines, uppercase artist, large title, secondary album line.

use super::motion::{clamp01, ease_in_out};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreditsFrame {
    pub active: bool,
    pub lyric_alpha: f64,
    pub lyric_blur: f64,
    pub poster_alpha: f64,
    pub poster_offset_y: f64,
    pub poster_scale: f64,
}

/// resolveSonnetCreditsFrame: staggers lyric defocus and poster entrance while remaining
/// deterministic under seeks.
pub fn resolve_credits_frame(time: f64, final_lyric_end: f64) -> CreditsFrame {
    let elapsed = time - final_lyric_end;
    if elapsed <= 0.0 {
        return CreditsFrame {
            active: false,
            lyric_alpha: 1.0,
            lyric_blur: 0.0,
            poster_alpha: 0.0,
            poster_offset_y: 0.04,
            poster_scale: 0.965,
        };
    }
    let lyric_exit = ease_in_out(clamp01(elapsed / 1.25));
    let poster_enter = ease_in_out(clamp01((elapsed - 0.38) / 1.55));
    CreditsFrame {
        active: true,
        lyric_alpha: 1.0 - lyric_exit,
        lyric_blur: lyric_exit * 18.0,
        poster_alpha: poster_enter,
        poster_offset_y: (1.0 - poster_enter) * 0.04,
        poster_scale: 0.965 + poster_enter * 0.035,
    }
}

pub fn has_metadata(title: &str, artist: &str, album: &str) -> bool {
    !title.trim().is_empty() || !artist.trim().is_empty() || !album.trim().is_empty()
}

/// buildSonnetCreditsPoster's fixed print geometry: the accent bar, the vertical hairline,
/// the secondary block and the bottom rule, in viewport space.
pub struct PosterGeometry {
    pub accent_bar: (f64, f64, f64, f64),
    pub hairline: (f64, f64, f64, f64),
    pub side_block: (f64, f64, f64, f64),
    pub bottom_rule: (f64, f64, f64),
    pub left: f64,
    pub content_width: f64,
    pub title_size: f64,
    pub detail_size: f64,
    pub artist_y: f64,
    pub title_y: f64,
    pub album_y: f64,
}

pub fn poster_geometry(width: f64, height: f64, lyrics_font_scale: f64) -> PosterGeometry {
    let left = (38.0f64).max(width * 0.105);
    let right = (38.0f64).max(width * 0.09);
    let content_width = (220.0f64).max(width - left - right);
    PosterGeometry {
        accent_bar: (left, height * 0.155, (42.0f64).max(width * 0.075), 5.0),
        hairline: (left, height * 0.155, 2.0, height * 0.57),
        side_block: (width - right - 8.0, height * 0.225, 8.0, height * 0.34),
        bottom_rule: (left, width - right, height * 0.79),
        left,
        content_width,
        title_size: (42.0f64).max((118.0f64).min(width * 0.088 * lyrics_font_scale)),
        detail_size: (13.0f64).max((25.0f64).min(width * 0.018 * lyrics_font_scale)),
        artist_y: height * 0.205,
        title_y: height * 0.285,
        album_y: height * 0.825,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_before_the_end() {
        let frame = resolve_credits_frame(10.0, 12.0);
        assert!(!frame.active);
        assert_eq!(frame.lyric_alpha, 1.0);
        assert_eq!(frame.poster_alpha, 0.0);
    }

    #[test]
    fn staggers_lyric_exit_before_poster() {
        // At 0.5s past the end the lyric is exiting but the poster has barely begun.
        let frame = resolve_credits_frame(12.5, 12.0);
        assert!(frame.active);
        assert!(frame.lyric_alpha < 0.8, "lyric fading: {}", frame.lyric_alpha);
        assert!(frame.lyric_blur > 0.0);
        assert!(frame.poster_alpha < frame.lyric_alpha, "poster lags the lyric exit");
    }

    #[test]
    fn fully_settled_late() {
        let frame = resolve_credits_frame(20.0, 12.0);
        assert_eq!(frame.lyric_alpha, 0.0);
        assert_eq!(frame.lyric_blur, 18.0);
        assert_eq!(frame.poster_alpha, 1.0);
        assert!((frame.poster_scale - 1.0).abs() < 1e-9);
        assert_eq!(frame.poster_offset_y, 0.0);
    }

    #[test]
    fn deterministic_under_seeks() {
        assert_eq!(resolve_credits_frame(13.3, 12.0), resolve_credits_frame(13.3, 12.0));
    }
}
