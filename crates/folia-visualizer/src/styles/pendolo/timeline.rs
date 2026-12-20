// Original pendoloTimeline.ts: the wheel anchor outside timed lines and the visible-arc fade.
use folia_core::Line;
use folia_lyrics::RenderHints;

/// Resolves the wheel anchor when playback is outside an actively timed lyric line.
pub fn fallback_anchor_index(lines: &[Line], current: i64, last_valid: i64, has_observed: bool, time: f64) -> f64 {
    if current >= 0 && (current as usize) < lines.len() {
        return current as f64;
    }
    if !has_observed {
        return -1.0;
    }
    if let Some(final_line) = lines.last() {
        let end = RenderHints::of(final_line).render_end;
        if time > end {
            return lines.len() as f64;
        }
    }
    last_valid as f64 + 0.5
}

pub const VISIBLE_ARC_DEG: f64 = 110.0;
pub const EDGE_FADE_DEG: f64 = 28.0;

/// Fades a lyric in only when its unwrapped wheel angle reaches the visible right-hand arc.
pub fn rotating_line_opacity(base_angle_deg: f64, wheel_rotation_deg: f64, base_opacity: f64) -> f64 {
    let visible = (base_angle_deg + wheel_rotation_deg).abs();
    if visible >= VISIBLE_ARC_DEG {
        return 0.0;
    }
    base_opacity * ((VISIBLE_ARC_DEG - visible) / EDGE_FADE_DEG).min(1.0)
}
