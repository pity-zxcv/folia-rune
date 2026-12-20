// Port of dioramaSceneConstants.ts — the window sizes, lifecycle distances, colour damping
// rates, follow-sing envelopes and neighbour opacity curves of the lyric corridor.

/// Which lines mount as 3D text + formations, relative to the current line.
pub const LINES_AHEAD: i64 = 3;
pub const LINES_BEHIND: i64 = 2;
/// The outgoing window during a transition is tighter — fewer meshes mounted per switch.
pub const OUTGOING_LINES_BEHIND: i64 = 2;
pub const OUTGOING_LINES_AHEAD: i64 = 1;
/// The corridor gets a longer window than the text — it must clear the visible band at both
/// ends (see the original's arithmetic: ahead 7×8−3.4=52 units, behind 6×8−15=33).
pub const CORRIDOR_LINES_AHEAD: i64 = 7;
pub const CORRIDOR_LINES_BEHIND: i64 = 6;
/// Neighbour line textures rasterised per animation frame — spreads a song change's cost.
pub const NEIGHBOR_RASTER_BUDGET: usize = 2;

/// Opacity for a non-active mounted line by signed offset: past lines stay as a muted
/// receding trail — bright enough to exist, never a second subtitle.
pub fn resolve_neighbor_line_opacity(offset: i64) -> f64 {
    match offset {
        -1 => 0.3,
        -2 => 0.1,
        1 => 0.34,
        2 => 0.16,
        3 => 0.06,
        _ => 0.0,
    }
}

/// Opacity for an outgoing corridor's lines during a transition: a soft uniform departing
/// glow — the fade-out is the camera flying away, not this curve.
pub fn resolve_outgoing_line_opacity(offset_from_outgoing: i64) -> f64 {
    if offset_from_outgoing == 0 {
        0.7
    } else if offset_from_outgoing.abs() <= 2 {
        0.45
    } else {
        0.25
    }
}

/// Nominal world size of one em of lyric text. A line is always exactly one row.
pub const LINE_FONT_SIZE: f64 = 0.62;
/// Fraction of the visible frame width a full line may occupy at the hero distance — fixed
/// reference so dolly motion genuinely foreshortens.
pub const TARGET_FRAME_WIDTH_FRACTION: f64 = 0.72;
/// Floor for the fit scale so a long line becomes small-but-readable.
pub const MIN_FIT_SCALE: f64 = 0.28;
/// Fog band: the +3 line and its set-piece are born inside the haze.
pub const FOG_NEAR: f64 = 12.0;
pub const FOG_FAR: f64 = 30.0;
/// Text-specific near-dissolve band, tighter than the shapes'.
pub const TEXT_DISSOLVE_START: f64 = 2.0;
pub const TEXT_DISSOLVE_END: f64 = 0.9;
/// Far end of the text lifecycle — entirely past the fog's far plane so it can never dim a
/// line the scene means to show; exists so a parked outgoing corridor reaches true zero
/// instead of reading as a ghost line (see the original's comment).
pub const TEXT_FADE_IN_START: f64 = 32.0;
pub const TEXT_FADE_IN_END: f64 = 40.0;
/// How quickly damped theme colours chase their targets — gentle so a song change's palette
/// eases over the same span the outgoing scene takes to recede.
pub const COLOR_DAMP_RATE: f64 = 1.2;
/// The classic reveal model: unsung dim, singing accent-lit, finished plain bright.
pub const ACTIVE_LINE_OPACITY: f64 = 0.92;
pub const UNSUNG_UNIT_OPACITY: f64 = 0.5;
/// Ceiling for the glow plane's additive opacity.
pub const UNIT_GLOW_MAX_OPACITY: f64 = 0.9;
/// 灵魂出窍: the ghost copy's opacity/lift/swell ceilings.
pub const SOUL_MAX_OPACITY: f64 = 0.6;
pub const SOUL_ACTIVE_LIFT_EM: f64 = 0.06;
pub const SOUL_DETACH_LIFT_EM: f64 = 0.5;
pub const SOUL_ACTIVE_SWELL: f64 = 0.1;
pub const SOUL_DETACH_SWELL: f64 = 0.3;
/// How long after a glyph finishes the ghost eases from registered to full flight.
pub const SOUL_HANDOFF_SECONDS: f64 = 0.5;
/// 渐变跟唱 wake: a brief hold at full tint, then a bounded decay to exactly 0.
pub const GRADIENT_HOLD_SECONDS: f64 = 0.35;
pub const GRADIENT_TRAIL_SECONDS: f64 = 1.8;

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Fast-attack / slow-release envelope step: rising chased quickly, falling slowly — nothing
/// music-reactive ever tracks raw per-frame values, so nothing can flicker.
pub fn step_envelope(current: f64, target: f64, attack: f64, release: f64, delta: f64) -> f64 {
    let rate = if target > current { attack } else { release };
    current + (target - current) * (1.0 - (-rate * delta).exp())
}

pub fn smoothstep01(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
