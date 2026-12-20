// Port of machi/engine/quality.ts — quality settings to actual render parameters, pure.
// Resolution and antialias may follow the global lyric-canvas tier. The automatic degrade
// walks a fixed order (supersample → edge MSAA → bloom → reflections → DoF → resolution →
// post AA → shadows, then around again), skipping steps already bottomed out, so the result
// only ever drops below what the user picked, never rises above it. Order reflects measured
// cost: supersampling doubles pixels; MSAA resolution is the next dearest; bloom, reflection
// and DoF are fractions of a millisecond; the static shadow map is nearly free and expensive
// to lose (every material recompiles), so it goes last.

/// Antialias modes: off, fxaa (post only), smaa (edge MSAA plus the post pass), ssaa (2× render).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Antialias {
    Off,
    Fxaa,
    Smaa,
    Ssaa,
}

/// Detail levels for shadows and reflections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailLevel {
    Off,
    Low,
    High,
}

impl DetailLevel {
    fn down(self) -> Self {
        match self {
            DetailLevel::High => DetailLevel::Low,
            DetailLevel::Low => DetailLevel::Off,
            DetailLevel::Off => DetailLevel::Off,
        }
    }
}

/// The user's quality choices; `None` on render_scale/antialias means follow the global tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiQuality {
    pub render_scale: Option<f64>,
    pub antialias: Option<Antialias>,
    pub shadows: DetailLevel,
    pub reflections: DetailLevel,
    pub glow: bool,
    pub adaptive: bool,
}

/// The global lyric render quality (resolution scale and whether antialias is on).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlobalQuality {
    pub scale: f64,
    pub antialias_on: bool,
}

pub const DEFAULT_GLOBAL: GlobalQuality = GlobalQuality { scale: 1.0, antialias_on: true };

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderQuality {
    pub pixel_ratio: f64,
    /// Scene target MSAA sample count.
    pub samples: u32,
    pub post_aa: PostAA,
    /// Ink sampling stride in internal pixels: keeps lines the same width under supersampling.
    pub ink_scale: f64,
    /// 0 means no shadow casting.
    pub shadow_map_size: u32,
    /// 0 means reflections aren't drawn.
    pub reflection_scale: f64,
    pub bloom: bool,
    pub streaks: bool,
    /// The depth-of-field bokeh layer (the tuning's strength is separate).
    pub dof: bool,
    pub antialias: Antialias,
    pub render_scale: f64,
    /// How many steps were actually applied (fewer than requested when bottomed out).
    pub degrade: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostAA {
    None,
    Fxaa,
    Smaa,
}

pub struct RenderQualityOptions {
    pub degrade: u32,
    pub device_pixel_ratio: f64,
    pub preview_mode: bool,
    pub global: GlobalQuality,
}

fn shadow_map_size(level: DetailLevel) -> u32 {
    match level {
        DetailLevel::Off => 0,
        DetailLevel::Low => 1024,
        DetailLevel::High => 2048,
    }
}

fn reflection_scale(level: DetailLevel) -> f64 {
    match level {
        DetailLevel::Off => 0.0,
        DetailLevel::Low => 0.3,
        DetailLevel::High => 0.5,
    }
}

/// High-DPI screens count at most 2× CSS pixels; supersampled total caps at 3.
const MAX_DEVICE_RATIO: f64 = 2.0;
const MAX_SUPERSAMPLED_RATIO: f64 = 3.0;
const SUPERSAMPLE: f64 = 2.0;
const SMAA_SAMPLES: u32 = 4;

/// One settled set after expanding follow-global.
#[derive(Debug, Clone, Copy)]
struct Settled {
    render_scale: f64,
    antialias: Antialias,
    msaa: bool,
    shadows: DetailLevel,
    reflections: DetailLevel,
    glow: bool,
    dof: bool,
}

/// One degrade step: push one item down a notch; None when already at the bottom (skipped).
fn degrade_steps() -> [fn(Settled) -> Option<Settled>; 8] {
    [
        |s| {
            if s.antialias == Antialias::Ssaa {
                Some(Settled { antialias: Antialias::Smaa, msaa: true, ..s })
            } else if s.render_scale > 1.0 {
                Some(Settled { render_scale: 1.0, ..s })
            } else {
                None
            }
        },
        |s| if s.antialias == Antialias::Smaa && s.msaa { Some(Settled { msaa: false, ..s }) } else { None },
        |s| if s.glow { Some(Settled { glow: false, ..s }) } else { None },
        |s| {
            if s.reflections != DetailLevel::Off {
                Some(Settled { reflections: s.reflections.down(), ..s })
            } else {
                None
            }
        },
        |s| if s.dof { Some(Settled { dof: false, ..s }) } else { None },
        |s| {
            let lower = if s.render_scale == 1.0 {
                Some(0.75)
            } else if s.render_scale == 0.75 {
                Some(0.5)
            } else {
                None
            };
            lower.map(|render_scale| Settled { render_scale, ..s })
        },
        |s| {
            let lower = match s.antialias {
                Antialias::Smaa => Some(Antialias::Fxaa),
                Antialias::Fxaa => Some(Antialias::Off),
                _ => None,
            };
            lower.map(|antialias| Settled { antialias, ..s })
        },
        |s| if s.shadows != DetailLevel::Off { Some(Settled { shadows: s.shadows.down(), ..s }) } else { None },
    ]
}

/// Expand follow-global into concrete values.
fn settle(quality: MachiQuality, global: GlobalQuality) -> Settled {
    Settled {
        render_scale: quality.render_scale.unwrap_or(global.scale),
        antialias: quality.antialias.unwrap_or(if global.antialias_on { Antialias::Smaa } else { Antialias::Off }),
        msaa: true,
        shadows: quality.shadows,
        reflections: quality.reflections,
        glow: quality.glow,
        dof: true,
    }
}

pub fn resolve_render_quality(quality: MachiQuality, options: &RenderQualityOptions) -> RenderQuality {
    // Previews don't follow the global tier either: the follow-global pair resolves against
    // the default (1×, SMAA) like other styles' previews.
    let global = if options.preview_mode { DEFAULT_GLOBAL } else { options.global };
    let mut settled = settle(quality, global);
    let wanted = if quality.adaptive && !options.preview_mode { options.degrade } else { 0 };
    let mut degrade = 0u32;
    let steps = degrade_steps();
    // Walk the circle in order, skipping bottomed-out steps; a full circle of skips is the floor.
    let mut index = 0;
    let mut idle = 0;
    while degrade < wanted && idle < steps.len() {
        match steps[index % steps.len()](settled) {
            Some(next) => {
                settled = next;
                degrade += 1;
                idle = 0;
            }
            None => idle += 1,
        }
        index += 1;
    }
    let mut antialias = settled.antialias;
    let mut shadows = settled.shadows;
    let mut glow = settled.glow;
    let mut render_scale = settled.render_scale;
    if options.preview_mode {
        if antialias == Antialias::Ssaa {
            antialias = Antialias::Smaa;
        }
        if shadows == DetailLevel::High {
            shadows = DetailLevel::Low;
        }
        glow = false;
        render_scale = 1.0;
    }
    let device = options.device_pixel_ratio.max(1.0).min(MAX_DEVICE_RATIO);
    // The internal pixel ratio without supersampling (the ink stride derives from it); a
    // scale above 1 is supersampling, handled like the ssaa antialias.
    let base = if options.preview_mode { 1.0 } else { device * render_scale.min(1.0) };
    let scaled = if render_scale > 1.0 { (base * render_scale).min(MAX_SUPERSAMPLED_RATIO).max(base) } else { base };
    let pixel_ratio = if antialias == Antialias::Ssaa {
        (scaled * SUPERSAMPLE).min(MAX_SUPERSAMPLED_RATIO).max(scaled)
    } else {
        scaled
    };
    RenderQuality {
        pixel_ratio,
        samples: if antialias == Antialias::Smaa && settled.msaa && !options.preview_mode { SMAA_SAMPLES } else { 0 },
        post_aa: match antialias {
            Antialias::Fxaa => PostAA::Fxaa,
            Antialias::Smaa => PostAA::Smaa,
            _ => PostAA::None,
        },
        ink_scale: pixel_ratio / base,
        shadow_map_size: shadow_map_size(shadows),
        reflection_scale: reflection_scale(settled.reflections),
        bloom: glow,
        streaks: glow,
        dof: settled.dof,
        antialias,
        render_scale,
        degrade,
    }
}

// —— Automatic degrade ————————————————————————————————————————————————

/// The original threshold (about 48fps at 60Hz): the computed threshold never goes higher.
const DEGRADE_MAX_FRAME_MS: f64 = 21.0;
/// The threshold never goes below 90fps, however high the screen's refresh.
const DEGRADE_MIN_FRAME_MS: f64 = 1000.0 / 90.0;
/// Falling behind means the average frame time exceeds the frame's proper interval by this much.
const DEGRADE_SLACK: f64 = 1.33;
/// This many consecutive slow checks before dropping a notch (one stutter doesn't count).
const DEGRADE_SLOW_CHECKS: u32 = 2;
/// After a drop, the average must fall below this share of the degrade-time average for the
/// drop to count as making things faster.
const DEGRADE_RELIEF: f64 = 0.95;
/// The slowest tenth within this factor of the fastest tenth means intervals bunch together.
const DEGRADE_STEADY: f64 = 1.2;

/// What the degrade remembers between checks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DegradeState {
    /// A frame's proper interval in ms (0 means no frame seen yet).
    pub refresh: f64,
    /// Consecutive slow checks.
    pub slow_checks: u32,
    /// The degrade-time average right after a drop (0 when none).
    pub degraded_average: f64,
    /// The interval the display was judged limited at (0 when none): proper intervals never
    /// read shorter afterwards. Cleared with the whole state on screen or cap changes.
    pub display_floor: f64,
}

impl DegradeState {
    pub fn new() -> Self {
        DegradeState { refresh: 0.0, slow_checks: 0, degraded_average: 0.0, display_floor: 0.0 }
    }
}

impl Default for DegradeState {
    fn default() -> Self {
        Self::new()
    }
}

/// The frame-time threshold in ms: the proper interval times slack, never below the 90fps
/// frame time, never above the original 21ms.
pub fn degrade_threshold(refresh: f64) -> f64 {
    if refresh > 0.0 {
        DEGRADE_MAX_FRAME_MS.min(DEGRADE_MIN_FRAME_MS.max(refresh * DEGRADE_SLACK))
    } else {
        DEGRADE_MAX_FRAME_MS
    }
}

pub struct DegradeStep {
    pub state: DegradeState,
    pub degrade: bool,
    pub average: f64,
    pub threshold: f64,
}

/// One degrade check, pure: `intervals` are this period's frame intervals in ms. The frame's
/// proper interval takes this period's fastest tenth, the smallest ever seen — a high-refresh
/// screen that can't keep up would otherwise double its own threshold. If a drop didn't make
/// things faster while intervals bunch together, the limit is the display's own refresh, and
/// the floor locks in so dynamic refresh rates don't bounce the machine into degrading again.
pub fn step_degrade(state: DegradeState, intervals: &[f64]) -> DegradeStep {
    let mut sorted: Vec<f64> = intervals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let fast = sorted.get((sorted.len() as f64 * 0.1).floor() as usize).copied().unwrap_or(0.0);
    let slow = sorted.get((sorted.len() as f64 * 0.9).floor() as usize).copied().unwrap_or(0.0);
    let average = intervals.iter().sum::<f64>() / intervals.len().max(1) as f64;
    let display_limited = state.degraded_average > 0.0
        && average >= state.degraded_average * DEGRADE_RELIEF
        && slow <= fast * DEGRADE_STEADY;
    let display_floor = if display_limited { fast } else { state.display_floor };
    let learned = if state.refresh > 0.0 && !display_limited { state.refresh.min(fast) } else { fast };
    let refresh = learned.max(display_floor);
    let threshold = degrade_threshold(refresh);
    if average <= threshold {
        return DegradeStep {
            state: DegradeState { refresh, slow_checks: 0, degraded_average: 0.0, display_floor },
            degrade: false,
            average,
            threshold,
        };
    }
    let slow_checks = state.slow_checks + 1;
    if slow_checks < DEGRADE_SLOW_CHECKS {
        return DegradeStep {
            state: DegradeState { refresh, slow_checks, degraded_average: 0.0, display_floor },
            degrade: false,
            average,
            threshold,
        };
    }
    DegradeStep {
        state: DegradeState { refresh, slow_checks: 0, degraded_average: average, display_floor },
        degrade: true,
        average,
        threshold,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quality() -> MachiQuality {
        MachiQuality {
            render_scale: None,
            antialias: None,
            shadows: DetailLevel::High,
            reflections: DetailLevel::High,
            glow: true,
            adaptive: true,
        }
    }

    fn options(degrade: u32) -> RenderQualityOptions {
        RenderQualityOptions { degrade, device_pixel_ratio: 2.0, preview_mode: false, global: DEFAULT_GLOBAL }
    }

    #[test]
    fn high_quality_at_zero_degrade() {
        let resolved = resolve_render_quality(quality(), &options(0));
        assert_eq!(resolved.samples, SMAA_SAMPLES, "edge MSAA on");
        assert_eq!(resolved.post_aa, PostAA::Smaa);
        assert_eq!(resolved.shadow_map_size, 2048);
        assert!(resolved.bloom);
        assert!(resolved.dof);
        assert!((resolved.pixel_ratio - 2.0).abs() < 1e-9, "device ratio at scale 1");
    }

    #[test]
    fn degrade_walks_the_fixed_order() {
        // One step: MSAA off or scale dropped? The first step hits supersample/scale — at
        // scale 1 there's nothing, so the second step (MSAA) fires first.
        let one = resolve_render_quality(quality(), &options(1));
        assert_eq!(one.samples, 0, "first effective step drops MSAA");
        assert_eq!(one.post_aa, PostAA::Smaa, "post SMAA stays");
        // Two steps: bloom follows.
        let two = resolve_render_quality(quality(), &options(2));
        assert!(!two.bloom, "then the glow");
        // Deep degrade: everything bottoms out and degrade counts fewer than asked.
        let deep = resolve_render_quality(quality(), &options(40));
        assert_eq!(deep.shadow_map_size, 0);
        assert_eq!(deep.post_aa, PostAA::None);
        assert!(deep.degrade < 40, "bottomed out: {}", deep.degrade);
    }

    #[test]
    fn non_adaptive_never_degrades() {
        let mut q = quality();
        q.adaptive = false;
        let resolved = resolve_render_quality(q, &options(5));
        assert_eq!(resolved.degrade, 0);
        assert!(resolved.bloom);
    }

    #[test]
    fn preview_is_fixed_and_modest() {
        let resolved = resolve_render_quality(
            quality(),
            &RenderQualityOptions { degrade: 4, device_pixel_ratio: 3.0, preview_mode: true, global: DEFAULT_GLOBAL },
        );
        assert!((resolved.pixel_ratio - 1.0).abs() < 1e-9);
        assert_eq!(resolved.samples, 0);
        assert!(!resolved.bloom);
        assert_eq!(resolved.shadow_map_size, 1024, "at most low shadows");
        assert_eq!(resolved.degrade, 0);
    }

    #[test]
    fn supersampling_doubles_and_caps() {
        let mut q = quality();
        q.antialias = Some(Antialias::Ssaa);
        let resolved = resolve_render_quality(q, &options(0));
        assert!((resolved.pixel_ratio - 3.0).abs() < 1e-9, "2× of the 2× device ratio caps at 3");
        assert!((resolved.ink_scale - 1.5).abs() < 1e-9, "ink stride tracks the ratio");
    }

    #[test]
    fn threshold_tracks_refresh_within_bounds() {
        // 60Hz (16.67ms): slack gives 22.2 but the cap holds 21.
        assert!((degrade_threshold(16.67) - 21.0).abs() < 0.01);
        // 120Hz (8.33ms): 11.1ms.
        assert!((degrade_threshold(8.33) - 11.09).abs() < 0.1);
        // 240Hz (4.17ms): floors at the 90fps frame time.
        assert!((degrade_threshold(4.17) - 1000.0 / 90.0).abs() < 0.01);
    }

    #[test]
    fn degrade_needs_consecutive_slow_checks() {
        let state = DegradeState::new();
        // Fast frames: never degrades.
        let step = step_degrade(state, &[10.0; 20]);
        assert!(!step.degrade);
        // Slow frames (30ms at 60Hz threshold 21): first check only counts.
        let step = step_degrade(step.state, &[30.0; 20]);
        assert!(!step.degrade, "one slow check is a stutter");
        let step = step_degrade(step.state, &[30.0; 20]);
        assert!(step.degrade, "two in a row drops a notch");
    }

    #[test]
    fn display_limited_locks_a_floor() {
        let mut state = DegradeState::new();
        // Establish the refresh around 60Hz, degrade once.
        state = step_degrade(state, &[30.0; 20]).state;
        state = step_degrade(state, &[30.0; 20]).state;
        // After the drop frames don't get faster but they're perfectly steady — that's the
        // display's own refresh rate, not the renderer falling behind.
        let step = step_degrade(DegradeState { degraded_average: 30.0, ..state }, &[30.0; 20]);
        assert!(step.state.display_floor > 0.0, "the floor locks in");
    }
}
