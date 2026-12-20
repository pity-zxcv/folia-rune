// Original tempera/temperaMotion.ts + temperaMotionEasing.ts + temperaEnterStyles.ts: pure
// absolute-time motion evaluation for Tempera. Every value derives from the clock and
// per-glyph constants, so a seek paints exactly the frame continuous playback would.
use super::layout::EnterStyle;

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn cubic_coordinate(point1: f64, point2: f64, time: f64) -> f64 {
    let inverse = 1.0 - time;
    3.0 * inverse * inverse * time * point1 + 3.0 * inverse * time * time * point2 + time * time * time
}

/// Resolves CSS-style cubic-bezier timing by solving the x curve before sampling y.
pub fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, value: f64) -> f64 {
    let target = clamp01(value);
    if target == 0.0 || target == 1.0 {
        return target;
    }
    let mut low = 0.0;
    let mut high = 1.0;
    let mut parameter = target;
    for _ in 0..12 {
        let x = cubic_coordinate(x1, x2, parameter);
        if x < target {
            low = parameter;
        } else {
            high = parameter;
        }
        parameter = (low + high) / 2.0;
    }
    cubic_coordinate(y1, y2, parameter)
}

/// Long, soft deceleration: decisive at the start, then a long creeping tail. The punch of
/// the fast opening is what gives the whole mode its motion.
pub fn ease_enter(value: f64) -> f64 {
    cubic_bezier(0.22, 1.0, 0.36, 1.0, value)
}

pub fn ease_in_out(value: f64) -> f64 {
    cubic_bezier(0.62, 0.0, 0.32, 1.0, value)
}

/// Mild anticipation on the way out; used for scale so glyphs settle with a small overshoot.
pub fn ease_soft_back(value: f64) -> f64 {
    let t = clamp01(value);
    let c = 1.42;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

pub struct EnterInput {
    pub enter_x: f64,
    pub enter_y: f64,
    pub enter_rotation: f64,
    pub enter_scale: f64,
}

pub struct EnterFrame {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    /// 0 when the style has no travel worth echoing (a stamp has nowhere to trail from).
    pub echo: f64,
}

// Every direction variant reuses the magnitude the layout already picked for this glyph, so
// switching style changes where a glyph comes from, never how far it has to come.
fn directional(
    input: &EnterInput,
    travel: f64,
    uniform: f64,
    dir_x: f64,
    dir_y: f64,
    rotation_scale: f64,
) -> EnterFrame {
    let magnitude = (input.enter_x * input.enter_x + input.enter_y * input.enter_y).sqrt();
    // Normalised, so the slight cross-axis lean tilts the approach without lengthening it.
    let length = (dir_x * dir_x + dir_y * dir_y).sqrt().max(1e-9);
    EnterFrame {
        x: (dir_x / length) * magnitude * travel,
        y: (dir_y / length) * magnitude * travel,
        rotation: input.enter_rotation * rotation_scale * travel,
        scale_x: uniform,
        scale_y: uniform,
        echo: travel,
    }
}

/// Resolves one style's offset/rotation/scale at a point in its entrance. `travel` runs
/// 1 → 0 across the window and `linear` the raw 0 → 1 progress.
pub fn enter_frame(style: EnterStyle, input: &EnterInput, travel: f64, linear: f64) -> EnterFrame {
    let settle = ease_soft_back(linear);
    let uniform = input.enter_scale + (1.0 - input.enter_scale) * settle;
    match style {
        EnterStyle::FromLeft => directional(input, travel, uniform, -1.0, 0.12, 0.4),
        EnterStyle::FromRight => directional(input, travel, uniform, 1.0, -0.12, 0.4),
        EnterStyle::FromAbove => directional(input, travel, uniform, 0.12, -1.0, 0.4),
        EnterStyle::FromBelow => directional(input, travel, uniform, -0.12, 1.0, 0.4),
        EnterStyle::Swing => {
            // The shot's own approach vector, but the glyph rotates in around its centre.
            EnterFrame {
                x: input.enter_x * 0.6 * travel,
                y: input.enter_y * 0.6 * travel,
                rotation: (input.enter_rotation
                    + (if input.enter_rotation == 0.0 { 1.0 } else { input.enter_rotation.signum() }) * 0.95)
                    * travel,
                scale_x: uniform,
                scale_y: uniform,
                echo: travel * 0.8,
            }
        }
        EnterStyle::Stamp => {
            // The one in-place style: slams down onto the page from oversize. No travel, so
            // no echo trail either.
            EnterFrame {
                x: 0.0,
                y: 0.0,
                rotation: input.enter_rotation * 0.6 * travel,
                scale_x: 1.0 + travel * 0.7,
                scale_y: 1.0 + travel * 0.7,
                echo: 0.0,
            }
        }
        EnterStyle::Slide => {
            // The shot's own fanned vector, straight in.
            EnterFrame {
                x: input.enter_x * travel,
                y: input.enter_y * travel,
                rotation: input.enter_rotation * travel,
                scale_x: uniform,
                scale_y: uniform,
                echo: travel,
            }
        }
    }
}

pub struct GlyphMotion<'a> {
    pub start_time: f64,
    pub settle_time: f64,
    /// When the grapheme stops being sung; drives the small current-glyph emphasis.
    pub end_time: f64,
    pub rotation: f64,
    pub enter_style: EnterStyle,
    /// When the post-sung release reaches full amplitude, bounded by the line's own duration.
    pub release_time: f64,
    /// Offset of this glyph from the block centre; the release scales it to widen tracking.
    pub tracking_x: f64,
    pub tracking_y: f64,
    pub input: &'a EnterInput,
}

pub struct MotionFrame {
    pub visible: bool,
    pub alpha: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    /// Separate axes: several entrance styles open the glyph on one axis only.
    pub scale_x: f64,
    pub scale_y: f64,
    /// Offset of the first motion echo, and its opacity; both die by the settle time.
    pub echo_x: f64,
    pub echo_y: f64,
    pub echo_alpha: f64,
}

const CURRENT_EMPHASIS: f64 = 0.05;
/// How long the sung swell takes to fall away once the glyph is done.
const EMPHASIS_DECAY: f64 = 0.26;
const ECHO_ALPHA: f64 = 0.5;
/// Longest window the *reveal* — opacity and the motion echo — may run over. The type has to
/// be readable while it travels; an echo that outlives the opening reads as a smear.
const MAX_REVEAL_WINDOW: f64 = 1.35;
/// How much wider the sung block gets. Deliberately small: this is tracking, not drift.
const RELEASE_TRACKING: f64 = 0.055;

/// Resolves one glyph's entrance plus the post-sung tracking release that keeps a finished
/// line alive without breaking its layout. `motion` is the tuning/theme-scaled amount; 0 pins
/// glyphs to their layout position.
pub fn glyph_motion(glyph: &GlyphMotion, time: f64, motion: f64) -> MotionFrame {
    let window = (glyph.settle_time - glyph.start_time).max(0.08);
    let linear = clamp01((time - glyph.start_time) / window);
    let travel = 1.0 - ease_enter(linear);
    let entrance = enter_frame(glyph.enter_style, glyph.input, travel, linear);
    // Opacity and the echo run on their own capped window; position and scale keep the full
    // stretched one, which is what turns a long line into one continuous move.
    let reveal = clamp01((time - glyph.start_time) / window.min(MAX_REVEAL_WINDOW));
    // Alpha resolves faster than position, so the glyph is readable while it is still moving.
    let alpha = ease_in_out(clamp01(reveal * 2.4));

    // Current-glyph emphasis is a small scale swell tracking the sung window itself — rise,
    // hold, decay — rather than counting down from the start over a synthetic length, so a
    // merged zero-length punctuation mark never pops on its own.
    let sung_window = glyph.end_time - glyph.start_time;
    let attack = (sung_window * 0.5).min(0.12);
    let emphasis = if sung_window <= 0.0 {
        0.0
    } else {
        ease_in_out(clamp01((time - glyph.start_time) / attack.max(0.02)))
            * (1.0 - ease_in_out(clamp01((time - glyph.end_time) / EMPHASIS_DECAY)))
    };

    // Release: once a glyph has been sung the block slowly opens its tracking instead of
    // freezing — a rigid centre-out expansion, because a drifting glyph would contradict the
    // deterministic typesetting the mode is built on. The ramp starts at the later of sung
    // and settled so it never fights the entrance.
    let release_start = glyph.end_time.max(glyph.settle_time);
    let release = ease_in_out(clamp01((time - release_start) / (glyph.release_time - release_start).max(0.001)));
    let spread = release * clamp01(motion) * RELEASE_TRACKING;
    let drift_x = glyph.tracking_x * spread;
    let drift_y = glyph.tracking_y * spread;

    // A muted motion setting pulls the entrance back toward the resting pose instead of
    // inverting it, so glyphMotion 0 pins every style to its layout position.
    let amount = clamp01(motion);
    let swell = emphasis * CURRENT_EMPHASIS * amount;
    MotionFrame {
        visible: time >= glyph.start_time,
        alpha,
        x: entrance.x * motion + drift_x,
        y: entrance.y * motion + drift_y,
        rotation: glyph.rotation + entrance.rotation * motion,
        scale_x: entrance.scale_x + (1.0 - entrance.scale_x) * (1.0 - amount) + swell,
        scale_y: entrance.scale_y + (1.0 - entrance.scale_y) * (1.0 - amount) + swell,
        echo_x: entrance.x * motion,
        echo_y: entrance.y * motion,
        echo_alpha: entrance.echo * (1.0 - ease_enter(reveal)) * ECHO_ALPHA * amount,
    }
}

/// Maps a shot-relative fraction onto seconds, clamped so a very short or very long shot
/// still animates at a watchable speed — ties block motion to the line's pace.
pub fn shot_paced_duration(shot_duration: f64, fraction: f64, min_seconds: f64, max_seconds: f64) -> f64 {
    (shot_duration * fraction).clamp(min_seconds, max_seconds)
}
