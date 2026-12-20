//! The automix transition cue and its ring overlay — upstream
//! services/automix/transitionCue.ts plus components/app/overlays/
//! AutomixTransitionAnimation.tsx. The decoder publishes the wall-clock shape
//! of every blend it starts (folia-player shared.rs); this module keeps the
//! UI-side record of what is running, and the ring draws it at 1:1.
//!
//! What is running is the fact and the publication is a nudge, exactly as
//! upstream: a ring mounting mid-blend (the settings preview is announced the
//! same click the switch flips) asks what is running rather than what was
//! last broadcast. The card half of the surface does not exist yet — the
//! now-playing toast is its own slice; the cue record already carries what
//! it will need.

use rune::el::{canvas, el};
use rune::{Color, El, Shape};

use crate::state::AppState;

/// Upstream MIN_DRAWN_SECONDS — a shorter blend is a flash, not a picture.
pub const MIN_DRAWN_SECONDS: f64 = 5.0;
const ENTER_MS: f64 = 760.0;
const EXIT_MS: f64 = 700.0;
const DISMISS_MS: f64 = 520.0;
/// Upstream NORMAL_END_SLACK_MS — a settle this close to the natural end is
/// the ending itself, not an interruption.
const NORMAL_END_SLACK_MS: f64 = 400.0;

/// One run of the ring, wall-clock anchored. `start_at_ms` is how far into
/// the blend the drawing picked it up — the seam winds to where the audio is.
#[derive(Clone)]
pub struct CueRun {
    pub seq: u64,
    pub seconds: f64,
    pub crossover: f64,
    /// Seconds per beat of the outgoing track in output time, 0 unmeasured.
    pub period: f64,
    pub started: std::time::Instant,
    pub start_at_ms: f64,
    /// Set when any key or click dismissed the ring — the fade-out start.
    pub dismissing: Option<std::time::Instant>,
}

/// Why neither animation draws this transition, upstream whyCueNotDrawn.
pub fn why_cue_not_drawn(seconds: f64, plain: bool) -> Option<&'static str> {
    if plain {
        return Some("a plain fade, not a mix");
    }
    if seconds < MIN_DRAWN_SECONDS {
        return Some("under the seconds worth drawing");
    }
    None
}

/// Per-frame sync of the cue record against the decoder's publication —
/// upstream's subscription + the mount-time read, merged because the rune
/// port repaints every frame while a blend runs anyway. Returns nothing;
/// `state.transition_cue` is the record the overlay reads.
pub fn sync(state: &mut AppState) {
    let seen = state.cue_seen_seq;
    let live = state.engine.as_ref().and_then(|engine| engine.transition_cue());
    let flush = state.engine.as_ref().map(|e| e.cue_flush_epoch()).unwrap_or(0);

    // A preview from the settings page is a real run as far as the ring is
    // concerned — it lives in cue_preview and is adopted below.
    let preview = state.cue_preview.take();

    if let Some((seq, seconds, crossover, period, plain, epoch)) = live {
        if seq != seen {
            state.cue_seen_seq = seq;
            // Upstream: the settings read at the moment the cue arrives.
            let switched_on = state.settings.audio.transition_animation_ring
                && matches!(state.settings.audio.transition_mode, folia_store::TransitionMode::Automix);
            let epoch_live = epoch == flush;
            if switched_on && epoch_live && why_cue_not_drawn(seconds, plain).is_none() {
                state.transition_cue = Some(CueRun {
                    seq,
                    seconds,
                    crossover,
                    period,
                    started: std::time::Instant::now(),
                    start_at_ms: 0.0,
                    dismissing: None,
                });
            }
        } else if state.transition_cue.is_some()
            && live.is_some_and(|(_, _, _, _, _, epoch)| epoch != flush)
        {
            // The blend this run draws was cut short — a skip flushes the
            // decoder, bumping the epoch: upstream's announceTransition(null)
            // at settle. Near the natural end it is the ending itself.
            let run = state.transition_cue.as_ref().expect("checked");
            let elapsed = run.started.elapsed().as_secs_f64() * 1000.0 + run.start_at_ms;
            if elapsed < run.seconds * 1000.0 - NORMAL_END_SLACK_MS {
                dismiss(state);
            }
        }
    }

    if let Some((seconds, crossover, period)) = preview {
        let switched_on = state.settings.audio.transition_animation_ring
            && matches!(state.settings.audio.transition_mode, folia_store::TransitionMode::Automix);
        if switched_on {
            state.transition_cue = Some(CueRun {
                seq: state.cue_seen_seq,
                seconds,
                crossover,
                period,
                started: std::time::Instant::now(),
                start_at_ms: 0.0,
                dismissing: None,
            });
        }
    }

    // The natural end: the run's own clock has run out including the exit.
    if let Some(run) = &state.transition_cue {
        let elapsed_ms = run.started.elapsed().as_secs_f64() * 1000.0 + run.start_at_ms;
        let total_ms = run.start_at_ms + run.seconds * 1000.0 + EXIT_MS;
        let gone = elapsed_ms >= total_ms
            || run.dismissing.is_some_and(|at| at.elapsed().as_secs_f64() * 1000.0 >= DISMISS_MS);
        if gone {
            state.transition_cue = None;
        }
    }
}

/// Any key, any left click — upstream's capture-phase dismissal. The point
/// is to get out of the way of whatever the listener is about to do.
pub fn dismiss(state: &mut AppState) {
    if let Some(run) = &mut state.transition_cue {
        if run.dismissing.is_none() {
            run.dismissing = Some(std::time::Instant::now());
        }
    }
}

fn srgba(rgb: u32, a: f32) -> Color {
    Color { r: ((rgb >> 16) & 0xff) as f32 / 255.0, g: ((rgb >> 8) & 0xff) as f32 / 255.0, b: (rgb & 0xff) as f32 / 255.0, a }
}

fn out_expo(t: f64) -> f64 {
    if t >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * t) }
}
fn out_quad(t: f64) -> f64 {
    1.0 - (1.0 - t) * (1.0 - t)
}
fn in_out_sine(t: f64) -> f64 {
    -0.5 * (f64::cos(std::f64::consts::PI * t) - 1.0)
}
fn in_out_quad(t: f64) -> f64 {
    if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 }
}

/// Points of the ring arc covering fractions [from, to] of the full circle,
/// clockwise from twelve o'clock, in the upstream 200×200 viewBox. Radius 66.
fn arc_points(from: f64, to: f64) -> Vec<[f32; 2]> {
    const CX: f64 = 100.0;
    const CY: f64 = 100.0;
    const R: f64 = 66.0;
    let span = (to - from).max(0.0);
    let steps = (span * 96.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let frac = from + span * i as f64 / steps as f64;
            let angle = frac * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
            [(CX + R * angle.cos()) as f32, (CY + R * angle.sin()) as f32]
        })
        .collect()
}

fn circle_points(cx: f64, cy: f64, r: f64) -> Vec<[f32; 2]> {
    (0..=24)
        .map(|i| {
            let angle = i as f64 / 24.0 * std::f64::consts::TAU;
            [(cx + r * angle.cos()) as f32, (cy + r * angle.sin()) as f32]
        })
        .collect()
}

/// The ring overlay, painted while a cue runs. Full-window, pointer-events
/// none — dismissal is wired in the key router and the scrim press, not here.
pub fn transition_ring_overlay(s: &AppState) -> Option<El> {
    let run = s.transition_cue.as_ref()?;

    let elapsed_ms = run.started.elapsed().as_secs_f64() * 1000.0 + run.start_at_ms;
    let total_ms = run.seconds * 1000.0;
    // The timeline position: the entrance and the sweep run from zero even
    // when the blend was picked up partway — upstream seeks the whole
    // timeline, so the entrance is wound past for a late join exactly as
    // there. `t` here IS the timeline time.
    let t = elapsed_ms;
    let frac = (t / total_ms).clamp(0.0, 1.0);
    let swap_ms = total_ms * run.crossover;

    // Reduced motion — upstream readReducedMotion('transitionOverlay').
    let calm = s.settings.graphics.motion.reduced(folia_store::MotionSurface::TransitionOverlay, false);

    // Root opacity/scale: entrance, then the exit at total, then dismissal.
    let mut opacity = if calm { out_quad(t / ENTER_MS) } else { out_expo(t / ENTER_MS) };
    let mut scale = if calm { 1.0 } else { 0.86 + 0.14 * out_expo(t / ENTER_MS) };
    if t > total_ms {
        let exit_t = ((t - total_ms) / EXIT_MS).clamp(0.0, 1.0);
        let e = in_out_quad(exit_t);
        opacity *= 1.0 - e;
        if !calm {
            scale *= 1.0 + 0.06 * e;
        }
    }
    if let Some(at) = run.dismissing {
        let d = (at.elapsed().as_secs_f64() * 1000.0 / DISMISS_MS).clamp(0.0, 1.0);
        opacity *= 1.0 - out_quad(d);
    }
    if opacity <= 0.002 {
        return None;
    }

    // Colors — upstream: theme accent or the daylight fallback; the rune
    // port's theme accent is the documented white fallback for now (same as
    // the player chrome). Daylight is false in the dark-glass port.
    let accent = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    let neutral = srgba(0xffffff, 0.42);
    let track = srgba(0xffffff, 0.09);

    // Tempo breathing — free-running, small enough to read as breathing out
    // of phase rather than a beat in the wrong place (upstream comment).
    let mut pulse_scale = 1.0f64;
    if !calm && run.period > 0.2 && run.period < 2.0 {
        let phase = (t / 1000.0 / run.period) % 1.0;
        pulse_scale = 1.0 + 0.018 * in_out_sine(phase);
    }

    // The viewBox is 200 units across a 176pt box; the scale and pulse both
    // multiply about the centre.
    let box_pt = 176.0f32;
    let unit = box_pt / 200.0;
    let root_scale = (scale * pulse_scale) as f32;

    let mut shape = Shape::new().view_box(200.0, 200.0);

    // Bloom — the glow gathers towards the handover and lets go after it.
    // Upstream is a radial-gradient disc; the shape canvas has no radial
    // gradient fill on circles, so the bloom is two soft alpha discs — the
    // documented approximation, same envelope exactly.
    let (bloom_opacity, bloom_scale) = if t <= swap_ms {
        let e = in_out_sine((t / swap_ms.max(1.0)).clamp(0.0, 1.0));
        (0.18 + (0.46 - 0.18) * e, 0.92 + (1.06 - 0.92) * e)
    } else {
        let e = in_out_sine(((t - swap_ms) / (total_ms - swap_ms).max(1.0)).clamp(0.0, 1.0));
        (0.46 + (0.14 - 0.46) * e, 1.06 + (0.95 - 1.06) * e)
    };
    let bloom_a = bloom_opacity * f64::from(opacity) * 0.18;
    let br = 66.0 * bloom_scale * 1.35;
    shape = shape.fill(circle_points(100.0, 100.0, br), Color { a: bloom_a as f32, ..accent });
    shape = shape.fill(circle_points(100.0, 100.0, br * 0.62), Color { a: (bloom_a * 0.8) as f32, ..accent });

    // The ring track, then the two arcs: outgoing shrinks ahead of the seam,
    // incoming grows behind it — linear, because the seam is where the mix is.
    shape = shape.stroke(arc_points(0.0, 1.0), 1.25, track);
    if frac < 1.0 {
        shape = shape.stroke(arc_points(frac, 1.0), 1.5, neutral);
    }
    if frac > 0.0 {
        shape = shape.stroke(arc_points(0.0, frac), 2.25, accent);
    }

    // The head: halo and dot riding the seam.
    let head_angle = frac * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
    let hx = 100.0 + 66.0 * head_angle.cos();
    let hy = 100.0 + 66.0 * head_angle.sin();
    shape = shape.fill(circle_points(hx, hy, 7.0), Color { a: 0.16, ..accent });
    shape = shape.fill(circle_points(hx, hy, 2.6), accent);

    // The tick at the crossover angle, announced faint from the start and
    // flaring as the seam arrives — the one editorialising the drawing does.
    let tick_t = t - (swap_ms - 220.0).max(0.0);
    let tick_opacity = if tick_t < 0.0 {
        0.22
    } else {
        let phase = (tick_t / 900.0).clamp(0.0, 1.0);
        // opacity keyframes 0.22 → 0.85 → 0.28 across the 900ms, outQuad segments.
        if phase < 0.5 {
            0.22 + (0.85 - 0.22) * out_quad(phase * 2.0)
        } else {
            0.85 + (0.28 - 0.85) * out_quad((phase - 0.5) * 2.0)
        }
    };
    let tick_scale = if calm { 1.0 } else {
        let phase = (tick_t.max(0.0) / 900.0).clamp(0.0, 1.0);
        if phase < 0.5 {
            1.0 + 0.35 * out_quad(phase * 2.0)
        } else {
            1.35 - 0.35 * out_quad((phase - 0.5) * 2.0)
        }
    };
    let swap_rad = (run.crossover * 360.0 - 90.0).to_radians();
    let tx = swap_rad.cos();
    let ty = swap_rad.sin();
    let r1 = 66.0 + 8.0;
    let r2 = 66.0 + 8.0 + 7.0 * tick_scale;
    shape = shape.line(
        [(100.0 + tx * r1) as f32, (100.0 + ty * r1) as f32],
        [(100.0 + tx * r2) as f32, (100.0 + ty * r2) as f32],
        1.5,
        rune::LineCap::Round,
        Color { a: (tick_opacity * f64::from(opacity)) as f32, ..accent },
    );

    // `.absolute` is load-bearing, same as palette_scrim/settings_overlay:
    // a full-size flow child lands one window-width right and the ring
    // never becomes visible.
    let root = el()
        .key("transition_ring")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .child(
            el().key("transition_ring_box")
                .w(box_pt * root_scale)
                .h(box_pt * root_scale)
                .child(canvas(shape).w_full().h_full()),
        );
    let _ = unit;
    Some(root.opacity(opacity as f32))
}
