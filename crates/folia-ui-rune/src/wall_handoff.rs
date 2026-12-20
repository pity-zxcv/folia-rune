//! Port of `components/wall/wallHandoff.ts`, the pure state machine of
//! `stores/useWallHandoffStore.ts`, and the pure halves of
//! `useBravaisWallHandoff.ts`. Timers, WAAPI and the zustand shell are host
//! concerns; the transitions model them as explicit steps the host drives.

// ---- wallHandoff.ts: the shared timetable ----

pub const WALL_HANDOFF_FLIP_OUT_MS: f64 = 150.0;
pub const WALL_HANDOFF_FLIP_IN_MS: f64 = 210.0;
pub const WALL_HANDOFF_STAGGER_MS_PER_CELL: f64 = crate::wall_motion::FLIP_STAGGER_MS_PER_CELL;
pub const WALL_HANDOFF_MAX_DELAY_MS: f64 = crate::wall_motion::FLIP_MAX_DELAY_MS;
/// One full wave: the farthest spot starts out, through its flip-in landing.
pub const WALL_HANDOFF_WAVE_MS: f64 =
    WALL_HANDOFF_MAX_DELAY_MS + WALL_HANDOFF_FLIP_OUT_MS + WALL_HANDOFF_FLIP_IN_MS;
pub const WALL_HANDOFF_FADE_MS: f64 = 180.0;
pub const WALL_HANDOFF_OPEN_MS: f64 = 400.0;
pub const WALL_HANDOFF_CLOSE_TIMEOUT_MS: f64 = 1200.0;
pub const WALL_HANDOFF_WAIT_TIMEOUT_MS: f64 = 1600.0;
pub const WALL_HANDOFF_PERSPECTIVE_PX: f64 = 1400.0;
pub const WALL_HANDOFF_OUT_EASE: [f64; 4] = [0.55, 0.0, 0.9, 0.45];
pub const WALL_HANDOFF_IN_EASE: [f64; 4] = [0.2, 0.7, 0.25, 1.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHandoffTiming {
    pub wave_ms: f64,
    pub fade_ms: f64,
    pub open_ms: f64,
    pub close_timeout_ms: f64,
    pub wait_timeout_ms: f64,
}

/// WALL_HANDOFF_TIMING — the director's default timetable.
pub const WALL_HANDOFF_TIMING: WallHandoffTiming = WallHandoffTiming {
    wave_ms: WALL_HANDOFF_WAVE_MS,
    fade_ms: WALL_HANDOFF_FADE_MS,
    open_ms: WALL_HANDOFF_OPEN_MS,
    close_timeout_ms: WALL_HANDOFF_CLOSE_TIMEOUT_MS,
    wait_timeout_ms: WALL_HANDOFF_WAIT_TIMEOUT_MS,
};

/// getWallHandoffPitchPx — the pitch in screen px (world pitch × scale).
pub fn get_wall_handoff_pitch_px(metrics: crate::lattice_wall::Metrics, scale: f64) -> f64 {
    crate::lattice_wall::get_pitch(metrics) * scale
}

/// getWallHandoffDelay — when a screen position flips out after the wave
/// starts. Flip-in = this + FLIP_OUT_MS.
pub fn get_wall_handoff_delay(point: (f64, f64), origin: (f64, f64), pitch_px: f64) -> f64 {
    let distance = ((point.0 - origin.0).powi(2) + (point.1 - origin.1).powi(2)).sqrt();
    WALL_HANDOFF_MAX_DELAY_MS.min((distance / pitch_px.max(1.0)) * WALL_HANDOFF_STAGGER_MS_PER_CELL)
}

/// getWallHandoffDirection — spots left of the origin turn left (-1).
pub fn get_wall_handoff_direction(point: (f64, f64), origin: (f64, f64)) -> i32 {
    if point.0 < origin.0 {
        -1
    } else {
        1
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHandoffRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn rect_center(rect: &WallHandoffRect) -> (f64, f64) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHandoffSpot {
    pub out_at: f64,
    pub in_at: f64,
    pub direction: i32,
}

/// getWallHandoffSpot — one spot's schedule, both halves relative to the
/// wave start.
pub fn get_wall_handoff_spot(
    rect: &WallHandoffRect,
    origin: (f64, f64),
    pitch_px: f64,
) -> WallHandoffSpot {
    let center = rect_center(rect);
    let out_at = get_wall_handoff_delay(center, origin, pitch_px);
    WallHandoffSpot {
        out_at,
        in_at: out_at + WALL_HANDOFF_FLIP_OUT_MS,
        direction: get_wall_handoff_direction(center, origin),
    }
}

pub fn rects_intersect(a: &WallHandoffRect, b: &WallHandoffRect) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

/// alignToPitch — the smallest step moving `from` onto `to`'s pitch grid,
/// in [-pitch/2, pitch/2).
pub fn align_to_pitch(from: f64, to: f64, pitch: f64) -> f64 {
    if pitch <= 0.0 {
        return 0.0;
    }
    let mut delta = (to - from) % pitch;
    if delta >= pitch / 2.0 {
        delta -= pitch;
    }
    if delta < -pitch / 2.0 {
        delta += pitch;
    }
    delta
}

/// resolveWallHandoffAlignment — expanded cards coincide when both walls
/// have one; otherwise only the grid lines align (at most half a pitch).
pub fn resolve_wall_handoff_alignment(
    home_card: Option<&WallHandoffRect>,
    lattice_card: Option<&WallHandoffRect>,
    home_grid_point: (f64, f64),
    lattice_grid_point: (f64, f64),
    pitch_px: f64,
) -> (f64, f64) {
    if let (Some(home), Some(lattice)) = (home_card, lattice_card) {
        return (home.x - lattice.x, home.y - lattice.y);
    }
    (
        align_to_pitch(lattice_grid_point.0, home_grid_point.0, pitch_px),
        align_to_pitch(lattice_grid_point.1, home_grid_point.1, pitch_px),
    )
}

// ---- useWallHandoffStore.ts: the session machine ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallHandoffDirection {
    ToLattice,
    FromLattice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallHandoffMode {
    Flip,
    Fade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallHandoffPhase {
    Closing,
    Waiting,
    Flipping,
    Opening,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallHandoffSide {
    Home,
    Lattice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallHandoffRole {
    In,
    Out,
}

/// resolveWallHandoffRole — which half this side plays in the session.
pub fn resolve_wall_handoff_role(
    direction: WallHandoffDirection,
    side: WallHandoffSide,
) -> WallHandoffRole {
    let leaving = match direction {
        WallHandoffDirection::ToLattice => WallHandoffSide::Home,
        WallHandoffDirection::FromLattice => WallHandoffSide::Lattice,
    };
    if side == leaving {
        WallHandoffRole::Out
    } else {
        WallHandoffRole::In
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WallHandoffSession {
    pub id: u64,
    pub direction: WallHandoffDirection,
    pub mode: WallHandoffMode,
    pub phase: WallHandoffPhase,
    pub home_ready: bool,
    pub lattice_ready: bool,
    pub origin: Option<(f64, f64)>,
    pub started_at: Option<f64>,
    pub see_through: Option<bool>,
    pub timing: WallHandoffTiming,
}

/// What the machine schedules next — the host's timer queue drives these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WallHandoffTimer {
    /// Finish the session after this many ms (clear it).
    FinishIn(f64),
    /// Move to `opening` after this many ms (then FinishIn(open_ms)).
    OpenIn(f64),
    /// to-lattice close timeout: start the wave regardless after this.
    CloseTimeoutIn(f64),
    /// from-lattice wait timeout: abandon after this unless ready.
    WaitTimeoutIn(f64),
    /// Nothing pending.
    None,
}

/// begin() — a fresh session plus the timer the host schedules. The fade
/// mode's home wall never closes its seam, so it starts ready.
pub fn begin_wall_handoff(
    id: u64,
    direction: WallHandoffDirection,
    mode: WallHandoffMode,
    see_through: Option<bool>,
    timing: WallHandoffTiming,
) -> (WallHandoffSession, WallHandoffTimer) {
    let session = WallHandoffSession {
        id,
        direction,
        mode,
        phase: match direction {
            WallHandoffDirection::ToLattice => WallHandoffPhase::Closing,
            WallHandoffDirection::FromLattice => WallHandoffPhase::Waiting,
        },
        home_ready: direction == WallHandoffDirection::ToLattice && mode == WallHandoffMode::Fade,
        lattice_ready: false,
        origin: None,
        started_at: None,
        see_through,
        timing,
    };
    let timer = match direction {
        WallHandoffDirection::ToLattice => WallHandoffTimer::CloseTimeoutIn(timing.close_timeout_ms),
        WallHandoffDirection::FromLattice => WallHandoffTimer::WaitTimeoutIn(timing.wait_timeout_ms),
    };
    (session, timer)
}

/// The result of a transition: the updated session (or none when finished)
/// and the next timer to schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct WallHandoffTransition {
    pub session: Option<WallHandoffSession>,
    pub timer: WallHandoffTimer,
    /// The wave started this step: the host reads origin/started_at.
    pub wave_started: bool,
}

fn no_change(session: &WallHandoffSession) -> WallHandoffTransition {
    WallHandoffTransition {
        session: Some(session.clone()),
        timer: WallHandoffTimer::None,
        wave_started: false,
    }
}

/// startWave — the shared step: fix the origin and start time, then either
/// finish (to-lattice, or from-lattice fade) or open after the wave.
fn start_wave(
    session: &WallHandoffSession,
    origin: Option<(f64, f64)>,
    now: f64,
) -> WallHandoffTransition {
    let mut next = session.clone();
    next.phase = WallHandoffPhase::Flipping;
    next.origin = Some(origin.unwrap_or((0.0, 0.0)));
    next.started_at = Some(now);
    let wave_ms = if next.mode == WallHandoffMode::Fade {
        next.timing.fade_ms
    } else {
        next.timing.wave_ms
    };
    let timer = match (next.direction, next.mode) {
        (WallHandoffDirection::ToLattice, _) => WallHandoffTimer::FinishIn(wave_ms),
        (WallHandoffDirection::FromLattice, WallHandoffMode::Fade) => {
            WallHandoffTimer::FinishIn(wave_ms)
        }
        (WallHandoffDirection::FromLattice, WallHandoffMode::Flip) => WallHandoffTimer::OpenIn(wave_ms),
    };
    WallHandoffTransition {
        session: Some(next),
        timer,
        wave_started: true,
    }
}

fn try_start_to_lattice(session: &WallHandoffSession, now: f64) -> Option<WallHandoffTransition> {
    if session.phase == WallHandoffPhase::Closing && session.home_ready && session.lattice_ready {
        Some(start_wave(session, session.origin, now))
    } else {
        None
    }
}

/// markHomeReady — the home wall reports. to-lattice: only while closing
/// (a late report must not rewrite the agreed origin/time); from-lattice:
/// only while waiting, and it immediately starts the wave.
pub fn mark_home_ready(
    session: &WallHandoffSession,
    report_origin: Option<(f64, f64)>,
    report_see_through: Option<bool>,
    report_reduced: bool,
    lattice_origin: Option<(f64, f64)>,
    now: f64,
) -> WallHandoffTransition {
    if session.home_ready {
        return no_change(session);
    }
    match session.direction {
        WallHandoffDirection::ToLattice => {
            if session.phase != WallHandoffPhase::Closing {
                return no_change(session);
            }
            let mut next = session.clone();
            next.home_ready = true;
            next.origin = report_origin;
            if let Some(started) = try_start_to_lattice(&next, now) {
                return started;
            }
            WallHandoffTransition {
                session: Some(next),
                timer: WallHandoffTimer::None,
                wave_started: false,
            }
        }
        WallHandoffDirection::FromLattice => {
            if session.phase != WallHandoffPhase::Waiting {
                return no_change(session);
            }
            let mut next = session.clone();
            next.home_ready = true;
            next.see_through = report_see_through.or(session.see_through);
            if report_reduced {
                next.mode = WallHandoffMode::Fade;
            }
            start_wave(&next, lattice_origin, now)
        }
    }
}

/// markLatticeReady — to-lattice only; starts the wave once both are ready.
pub fn mark_lattice_ready(session: &WallHandoffSession, now: f64) -> WallHandoffTransition {
    if session.lattice_ready || session.direction != WallHandoffDirection::ToLattice {
        return no_change(session);
    }
    let mut next = session.clone();
    next.lattice_ready = true;
    if let Some(started) = try_start_to_lattice(&next, now) {
        return started;
    }
    WallHandoffTransition {
        session: Some(next),
        timer: WallHandoffTimer::None,
        wave_started: false,
    }
}

/// The close timeout firing: start the wave with whatever origin is known.
pub fn close_timeout_fired(session: &WallHandoffSession, now: f64) -> WallHandoffTransition {
    start_wave(session, session.origin, now)
}

/// The wait timeout firing: abandon only a still-waiting session.
pub fn wait_timeout_fired(session: &WallHandoffSession) -> WallHandoffTransition {
    if session.phase == WallHandoffPhase::Waiting {
        WallHandoffTransition {
            session: None,
            timer: WallHandoffTimer::None,
            wave_started: false,
        }
    } else {
        no_change(session)
    }
}

/// The wave timer firing: from-lattice flip moves to opening, everything
/// else finishes.
pub fn wave_finished(session: &WallHandoffSession) -> WallHandoffTransition {
    if session.direction == WallHandoffDirection::FromLattice
        && session.mode == WallHandoffMode::Flip
        && session.phase == WallHandoffPhase::Flipping
    {
        let mut next = session.clone();
        next.phase = WallHandoffPhase::Opening;
        WallHandoffTransition {
            session: Some(next),
            timer: WallHandoffTimer::FinishIn(session.timing.open_ms),
            wave_started: false,
        }
    } else {
        WallHandoffTransition {
            session: None,
            timer: WallHandoffTimer::None,
            wave_started: false,
        }
    }
}

// ---- useBravaisWallHandoff.ts: the home wall's half ----

/// veil fade-in/out (bravais.css .bravais-handoff-veil).
pub const HANDOFF_VEIL_FADE_MS: f64 = 200.0;
/// Back to the library wall: a loading layer holds the wave at most this long.
pub const HANDOFF_LOADING_GRACE_MS: f64 = 500.0;
/// With windows on the wall the visualizer install settles while Lattice is still.
pub const HANDOFF_SEE_THROUGH_SETTLE_MS: f64 = 280.0;
/// The upright tween lags the seam close by under a frame; measure after two.
pub const HANDOFF_TILT_SETTLE_SLACK_MS: f64 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BravaisWallHandoffState {
    pub seam_closed: bool,
    pub veil_on: bool,
    pub overlays_off: bool,
    pub hold: bool,
}

/// resolveBravaisWallHandoffState — how the session wants this wall posed.
/// Grain and vignette: only the top wall's copy survives — entering Lattice
/// the closing keeps this wall's (Lattice's is off), from the flip on they
/// swap; coming back this wall sits under Lattice until opening.
pub fn resolve_bravais_wall_handoff_state(
    direction: WallHandoffDirection,
    mode: WallHandoffMode,
    phase: WallHandoffPhase,
) -> BravaisWallHandoffState {
    let role = resolve_wall_handoff_role(direction, WallHandoffSide::Home);
    let flip = mode == WallHandoffMode::Flip;
    let closed = flip
        && (role == WallHandoffRole::Out
            || (role == WallHandoffRole::In && phase != WallHandoffPhase::Opening));
    BravaisWallHandoffState {
        seam_closed: closed,
        veil_on: closed,
        overlays_off: flip
            && (phase == WallHandoffPhase::Flipping
                || (role == WallHandoffRole::In && phase == WallHandoffPhase::Waiting)),
        hold: flip && role == WallHandoffRole::In && phase == WallHandoffPhase::Waiting,
    }
}

/// handoffCloseWaitMs — into-Lattice closing waits for the seam tween, the
/// veil fade and the un-tilt (plus two slack frames) before measuring.
pub fn handoff_close_wait_ms(
    open_width: f64,
    tilt_deg: f64,
    see_through: bool,
    reduced_motion: bool,
) -> f64 {
    if reduced_motion {
        return 0.0;
    }
    let seam_ms = if open_width > 0.5 {
        crate::bravais::BRAVAIS_SEAM_TWEEN_S as f64 * 1000.0
    } else {
        0.0
    };
    let veil_ms = if see_through { HANDOFF_VEIL_FADE_MS } else { 0.0 };
    let tilt_ms = if tilt_deg.abs() >= 0.001 {
        crate::bravais::BRAVAIS_SEAM_TWEEN_S as f64 * 1000.0 + HANDOFF_TILT_SETTLE_SLACK_MS
    } else {
        0.0
    };
    seam_ms.max(veil_ms).max(tilt_ms)
}

// ---- wallHandoffPresentation.ts: App's mounts during a handoff ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatticeOpacity {
    /// false = no initial override (the wall is already up).
    pub initial: Option<f64>,
    pub animate: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHandoffPresentation {
    /// Home layer survives because of the handoff (into Lattice).
    pub keeps_home: bool,
    /// Lattice survives because of the handoff (back, until the wave ends).
    pub keeps_lattice: bool,
    /// During the handoff both layers' own fades are off, both ignore input.
    pub active: bool,
    /// The handoff wants the visualizer up (windows open / about to).
    pub keeps_visualizer: bool,
    /// Reduced-motion cross-fade opacity for Lattice.
    pub lattice_opacity: Option<LatticeOpacity>,
    /// Cross-fade duration in seconds.
    pub fade_seconds: f64,
}

/// resolveWallHandoffPresentation — into Lattice home stays fully shown
/// while Lattice lands on top; coming back Lattice stays until the wave is
/// over. The visualizer pads under closing windows (into-Lattice closing,
/// or the whole fade), and mounts as soon as the returning home wall
/// reports windows. Solid walls never touch it.
pub fn resolve_wall_handoff_presentation(
    session: Option<&WallHandoffSession>,
) -> WallHandoffPresentation {
    let Some(session) = session else {
        return WallHandoffPresentation {
            keeps_home: false,
            keeps_lattice: false,
            active: false,
            keeps_visualizer: false,
            lattice_opacity: None,
            fade_seconds: 0.0,
        };
    };
    let to_lattice = session.direction == WallHandoffDirection::ToLattice;
    let fade = session.mode == WallHandoffMode::Fade;
    let keeps_visualizer = session.see_through == Some(true)
        && if to_lattice {
            session.phase == WallHandoffPhase::Closing || fade
        } else {
            true
        };
    let lattice_opacity = if fade {
        Some(if to_lattice {
            LatticeOpacity {
                initial: Some(0.0),
                animate: if session.phase == WallHandoffPhase::Closing { 0.0 } else { 1.0 },
            }
        } else {
            LatticeOpacity {
                initial: None,
                animate: if session.phase == WallHandoffPhase::Waiting { 1.0 } else { 0.0 },
            }
        })
    } else {
        None
    };
    WallHandoffPresentation {
        keeps_home: to_lattice,
        keeps_lattice: !to_lattice
            && (session.phase == WallHandoffPhase::Waiting
                || session.phase == WallHandoffPhase::Flipping),
        active: true,
        keeps_visualizer,
        lattice_opacity,
        fade_seconds: session.timing.fade_ms / 1000.0,
    }
}

// ---- The flip rendering half: rotateY as a pure function of time ----
//
// Upstream `LatticePoster.tsx` flipRotate/flipTransition: the out role runs
// rotateY 0 → 90·direction degrees over FLIP_OUT_MS on OUT_EASE after its
// delay; the in role holds edge-on at −90·direction and runs to 0 over
// FLIP_IN_MS on IN_EASE after `in_at`. Angles here are radians in the CSS
// sense — positive turns the right edge away, the same sign rune's
// `El::rotate_y` documents, so no conversion beyond degrees→radians.

const DEG_TO_RAD: f64 = std::f64::consts::PI / 180.0;

fn ease_out_flip(progress: f64) -> f64 {
    crate::collection::framer_cubic_bezier(
        WALL_HANDOFF_OUT_EASE[0],
        WALL_HANDOFF_OUT_EASE[1],
        WALL_HANDOFF_OUT_EASE[2],
        WALL_HANDOFF_OUT_EASE[3],
        progress,
    )
}

fn ease_in_flip(progress: f64) -> f64 {
    crate::collection::framer_cubic_bezier(
        WALL_HANDOFF_IN_EASE[0],
        WALL_HANDOFF_IN_EASE[1],
        WALL_HANDOFF_IN_EASE[2],
        WALL_HANDOFF_IN_EASE[3],
        progress,
    )
}

/// The leaving wall's rotateY `elapsed_ms` after the wave start, for a tile
/// whose flip-out begins at `delay_ms`. 0 before the delay, ±90° at the end
/// (edge-on: rune culls it there, exactly as upstream's half-turned card).
pub fn flip_out_angle(direction: i32, elapsed_ms: f64, delay_ms: f64) -> f64 {
    let t = ((elapsed_ms - delay_ms) / WALL_HANDOFF_FLIP_OUT_MS).clamp(0.0, 1.0);
    90.0 * direction as f64 * DEG_TO_RAD * ease_out_flip(t)
}

/// The arriving wall's rotateY `elapsed_ms` after the wave start, for a tile
/// whose flip-in begins at `delay_ms` (its spot's `in_at`). Edge-on at
/// −90·direction before the delay — upstream's initial={{ rotateY: -90 }}
//  hold — landing exactly upright at the end of IN_EASE.
pub fn flip_in_angle(direction: i32, elapsed_ms: f64, delay_ms: f64) -> f64 {
    let t = ((elapsed_ms - delay_ms) / WALL_HANDOFF_FLIP_IN_MS).clamp(0.0, 1.0);
    90.0 * direction as f64 * DEG_TO_RAD * (ease_in_flip(t) - 1.0)
}

/// What one tile of one wall does in the wave, resolved per frame. Upstream
/// caches this per (session, phase, aligned); the port evaluates it in the
/// per-frame view pass, which is the same object identity-wise since the
/// inputs only change with the session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlipRender {
    /// Not in a flipping handoff — draw upright, no perspective layer.
    Upright,
    /// Arriving wall before the wave reaches it: edge-on hold.
    Hold,
    /// rotateY in radians this frame (CSS sign sense).
    Angle(f64),
}

/// resolvePosterFlip — one tile's render state. `role` is this wall's role
/// in the session, `started_at_ms`/`now_ms` share the store's clock,
/// `delay_ms` is the tile's `out_at` (out role) or `in_at` (in role). The
/// out role flips away and stays edge-on; the in role holds edge-on until
/// its moment. Upstream unmounts the leaving layer when the wave ends — the
/// machine's FinishIn timer does the same here, so the held edge-on tail is
/// never visible either way.
pub fn resolve_poster_flip(
    role: WallHandoffRole,
    direction: i32,
    delay_ms: f64,
    started_at_ms: f64,
    now_ms: f64,
) -> FlipRender {
    let elapsed = now_ms - started_at_ms;
    match role {
        WallHandoffRole::Out => FlipRender::Angle(flip_out_angle(direction, elapsed, delay_ms)),
        WallHandoffRole::In => {
            if elapsed < 0.0 {
                FlipRender::Hold
            } else {
                FlipRender::Angle(flip_in_angle(direction, elapsed, delay_ms))
            }
        }
    }
}

/// The session slice a wall's view pass needs to render the wave, resolved
/// for THAT wall (role already mapped by side). Screen-space origin in
/// client pixels; `started_at_ms`/`now` share the host store's clock
/// (unix epoch ms in folia-app-rune).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHandoffView {
    pub role: WallHandoffRole,
    pub mode: WallHandoffMode,
    pub phase: WallHandoffPhase,
    pub origin: Option<(f64, f64)>,
    pub started_at_ms: Option<f64>,
}

impl WallHandoffView {
    /// The wave is running (or finished but the session not yet torn down —
    /// upstream keeps the final pose until unmount).
    pub fn started(&self) -> bool {
        matches!(self.phase, WallHandoffPhase::Flipping | WallHandoffPhase::Opening)
            && self.origin.is_some()
            && self.started_at_ms.is_some()
    }
}

/// One tile's flip resolution inside a wall's view pass — the port of the
/// per-poster half of `useLatticeWallHandoff.ts`/`useBravaisWallHandoff.ts`
/// (getPosterHandoff), with the framer keyframes folded into the angle
/// evaluation. `rect_screen` is the tile's client-space rect, `viewport`
/// the client size (the upstream `origin ?? viewportCenter()` fallback).
/// Returns `FlipRender::Upright` whenever the wave does not touch this tile.
pub fn poster_flip_in_wave(
    view: &WallHandoffView,
    rect_screen: &WallHandoffRect,
    pitch_px: f64,
    viewport: (f64, f64),
    now_ms: f64,
) -> FlipRender {
    if view.mode != WallHandoffMode::Flip {
        return FlipRender::Upright;
    }
    if !view.started() {
        return match view.role {
            // The arriving wall mounts edge-on from the first frame
            // (upstream initial={{ rotateY: -90 }}), the leaving wall is
            // still upright until the wave starts.
            WallHandoffRole::In => FlipRender::Hold,
            WallHandoffRole::Out => FlipRender::Upright,
        };
    }
    let origin = view.origin.unwrap_or((viewport.0 / 2.0, viewport.1 / 2.0));
    let spot = get_wall_handoff_spot(rect_screen, origin, pitch_px);
    let started = view.started_at_ms.unwrap_or(now_ms);
    let delay = match view.role {
        WallHandoffRole::Out => spot.out_at,
        WallHandoffRole::In => spot.in_at,
    };
    resolve_poster_flip(view.role, spot.direction, delay, started, now_ms)
}
