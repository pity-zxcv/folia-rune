//! `fumeTextStyle.ts`: passed-line styles, the hold-ratio driven fade, and dimming curve.

use folia_core::Line;
use folia_lyrics::RenderHints;

use super::math::{clamp, ease_in_cubic};

/// `resolvePassedTextStyle` for the standard hold (dimmed existed only as the migration source).
#[derive(Debug, Clone, Copy)]
pub struct PassedStyle {
    pub opacity: f64,
    pub glow_multiplier: f64,
    pub shadow_alpha_base: f64,
    pub shadow_alpha_trail: f64,
}

pub fn passed_text_style(hero: bool) -> PassedStyle {
    PassedStyle {
        opacity: if hero { 0.74 } else { 0.58 },
        glow_multiplier: 1.0,
        shadow_alpha_base: 0.1,
        shadow_alpha_trail: 0.16,
    }
}

/// `resolvePassedDimAmount`: 0 is the fully printed look, 1 the fully dimmed passed look.
pub fn passed_dim_amount(time: f64, passed_at: f64, fade_duration: f64) -> f64 {
    if !time.is_finite() || !passed_at.is_finite() || !fade_duration.is_finite() || fade_duration <= 0.0 {
        return 1.0;
    }
    let age = (time - passed_at).max(0.0);
    ease_in_cubic(clamp(age / fade_duration, 0.0, 1.0))
}

/// `resolveFumePassedFadeDuration`: scales with the song length; ratio >= 1 keeps text forever.
pub fn passed_fade_duration(lines: &[Line], text_hold_ratio: f64) -> f64 {
    if text_hold_ratio >= 1.0 {
        return f64::INFINITY;
    }
    let mut timed: Vec<(f64, f64)> = lines
        .iter()
        .map(|line| (line.start, RenderHints::of(line).render_end))
        .filter(|(start, end)| start.is_finite() && end.is_finite() && end >= start)
        .collect();
    timed.sort_by(|left, right| left.0.total_cmp(&right.0));
    if timed.len() <= 1 {
        return clamp(8.0 * text_hold_ratio, 2.4, 130.0);
    }
    let total = (timed.last().unwrap().1 - timed.first().unwrap().0).max(0.0);
    clamp(total * text_hold_ratio, 2.4, 130.0)
}
