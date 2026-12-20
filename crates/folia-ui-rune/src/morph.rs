//! The shared-element morph system: production `grid/transitions.rs` ported
//! verbatim where it is renderer-independent (which production designed it
//! to be — "iced only consumes snapshots of it"), plus the flight math and a
//! rune element form of the carrier overlay.
//!
//! Constants, state machine transitions, the spring flight curve, artwork
//! identity and the likeness cells are character-identical to production;
//! the only adaptation is that reduced-motion is a parameter rather than the
//! iced-side `motion::reduced` read.

use std::time::Instant;

pub const OBSERVATION_WINDOW_MS: u128 = 450;
pub const PLAN_TTL_MS: u128 = 2400;
pub const FLIGHT_MS: f32 = 460.0;
pub const HANDOVER_MS: f32 = 140.0;
pub const TURN_AWAY_MS: f32 = 140.0;
pub const TURN_IN_MS: f32 = 260.0;
pub const FADE_OVER_HERO_MS: f32 = 140.0;
pub const FADE_ALONE_MS: f32 = 260.0;
pub const PICTURE_WAIT_MS: u128 = 1200;
pub const LIKENESS_WAIT_MS: u128 = 150;
pub const SAME_PLACE_PX: f32 = 8.0;
pub const CELLS: usize = 8;
pub const ALIKE_UNDER: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl MorphRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a, b| a + (b - a) * t;
        Self::new(mix(self.x, to.x), mix(self.y, to.y), mix(self.width, to.width), mix(self.height, to.height))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MorphCard {
    pub rect: MorphRect,
    pub radius: f32,
    pub url: Option<String>,
    pub proportions: f32,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MorphPending {
    pub card: MorphCard,
    pub source_key: Option<String>,
    pub was_open: bool,
    pub depth: usize,
    pub captured_at: Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MorphPlan {
    Morph { cover_url: Option<String>, title: Option<String> },
    Cascade,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MorphExit {
    pub from: MorphCard,
    pub source_key: Option<String>,
    pub nested: bool,
    pub armed_depth: usize,
    pub armed_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarrierPhase {
    Waiting,
    Flying,
    Landing,
}

/// The depth-bound shared-element state, verbatim from production.
#[derive(Debug, Default)]
pub struct MorphStore {
    pub pending: Option<MorphPending>,
    pub plan: Option<MorphPlan>,
    pub plan_depth: usize,
    pub plan_at: Option<Instant>,
    pub last_home: Option<MorphPending>,
    pub last_home_root: String,
    pub last_source: Option<MorphPending>,
    pub last_source_depth: usize,
    /// Upstream lastSourceNavigation identity binding: the host stamps a
    /// serial that changes on every navigation mutation; a nested exit only
    /// lands on the source captured for THIS navigation.
    pub last_source_nav_serial: u64,
    pub exit: Option<MorphExit>,
    pub carrier: Option<CarrierPhase>,
}

impl MorphStore {
    pub fn capture(&mut self, pending: MorphPending) {
        self.pending = Some(pending);
        self.plan = None;
        self.plan_at = None;
        self.exit = None;
    }

    pub fn ack_pending(&mut self) {
        self.pending = None;
    }

    pub fn commit_plan(&mut self, plan: MorphPlan, depth: usize) {
        self.plan = Some(plan);
        self.plan_depth = depth;
        self.plan_at = Some(Instant::now());
    }

    pub fn plan_for_depth(&self, depth: usize, now: Instant) -> Option<&MorphPlan> {
        if self.plan_depth != depth {
            return None;
        }
        if self.plan_at.is_some_and(|at| now.saturating_duration_since(at).as_millis() > PLAN_TTL_MS) {
            return None;
        }
        self.plan.as_ref()
    }

    pub fn plan_for_opening(&self) -> MorphPlan {
        self.pending.as_ref().map_or(MorphPlan::Cascade, |pending| MorphPlan::Morph {
            cover_url: pending.card.url.clone(),
            title: pending.card.title.clone(),
        })
    }

    pub fn set_last_home(&mut self, home: MorphPending, root: String) {
        self.last_home = Some(home);
        self.last_home_root = root;
    }

    pub fn set_last_source(&mut self, source: MorphPending, depth: usize, nav_serial: u64) {
        self.last_source = Some(source);
        self.last_source_depth = depth;
        self.last_source_nav_serial = nav_serial;
    }

    /// Top-level back is armed only while the navigation root is still the
    /// collection the home card opened.
    pub fn arm_exit(&mut self, from: MorphCard, root: Option<&str>, depth: usize) -> bool {
        let Some(home) = self.last_home.clone() else { return false };
        if root != Some(self.last_home_root.as_str()) {
            return false;
        }
        self.exit = Some(MorphExit {
            from,
            source_key: home.source_key.clone(),
            nested: false,
            armed_depth: depth,
            armed_at: Instant::now(),
        });
        self.plan = None;
        self.plan_at = None;
        true
    }

    /// Nested back lands on the card captured for this nesting level; its
    /// target page receives a depth-1 plan.
    pub fn arm_nested_exit(&mut self, from: MorphCard, depth: usize, nav_serial: u64) {
        self.exit = Some(MorphExit {
            from: from.clone(),
            source_key: None,
            nested: true,
            armed_depth: depth,
            armed_at: Instant::now(),
        });
        let lands = self
            .last_source
            .as_ref()
            .filter(|_| self.last_source_depth == depth && depth > 1 && self.last_source_nav_serial == nav_serial)
            .map(|source| source.card.clone())
            .unwrap_or(from);
        self.commit_plan(MorphPlan::Morph { cover_url: lands.url, title: lands.title }, depth.saturating_sub(1));
    }

    /// Forward consumption keeps `last_home` for the eventual reverse flight;
    /// back consumption releases it.
    pub fn consume(&mut self) {
        let backing_out = self.exit.is_some();
        self.plan = None;
        self.plan_at = None;
        self.exit = None;
        if backing_out {
            self.last_source = None;
            self.last_source_depth = 0;
            self.last_source_nav_serial = 0;
        } else {
            self.pending = None;
        }
    }

    pub fn discard_stale_capture(&mut self, now: Instant) {
        if self.pending.as_ref().is_some_and(|pending| {
            now.saturating_duration_since(pending.captured_at).as_millis() > OBSERVATION_WINDOW_MS
        }) {
            self.pending = None;
        }
        if self.plan_at.is_some_and(|at| now.saturating_duration_since(at).as_millis() > PLAN_TTL_MS) {
            self.plan = None;
            self.plan_at = None;
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// overlayTakenDown: an armed exit never survives the overlay — the
    /// next mount would start it from a card that is long gone.
    pub fn overlay_taken_down(&mut self) {
        if self.exit.is_some() {
            self.consume();
        }
        self.carrier = None;
    }
}

/// Upstream spring flight: RESPONSE .36, DAMPING .86, normalized 0..1.
pub fn flight_progress(time: f32) -> f32 {
    if time <= 0.0 {
        return 0.0;
    }
    if time >= 1.0 {
        return 1.0;
    }
    let seconds = time * (FLIGHT_MS / 1000.0);
    let response = 0.36f32;
    let damping = 0.86f32;
    let natural = std::f32::consts::TAU / response;
    let damped = natural * (1.0 - damping * damping).sqrt();
    let decay = (-damping * natural * seconds).exp();
    1.0 - decay * ((damped * seconds).cos() + ((damping * natural) / damped) * (damped * seconds).sin())
}

pub use crate::cover_url::{artwork_of, same_artwork, sized_cover_url};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverKind {
    Turn,
    Plain,
    Alone,
}

pub fn handover_kind(stand_in: MorphRect, hero: Option<MorphRect>, same_picture: bool) -> HandoverKind {
    let Some(hero) = hero else { return HandoverKind::Alone };
    let a = hero.center();
    let b = stand_in.center();
    let apart = (a.0 - b.0).hypot(a.1 - b.1);
    if apart > SAME_PLACE_PX || same_picture { HandoverKind::Plain } else { HandoverKind::Turn }
}

/// Average RGB cells of an RGBA image's middle square; the fixture-level
/// equivalent of browser canvas readback.
pub fn cells_of_rgba(width: usize, height: usize, rgba: &[u8]) -> Option<Vec<f32>> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    let side = width.min(height);
    let left = (width - side) / 2;
    let top = (height - side) / 2;
    let mut cells = vec![0f32; CELLS * CELLS * 3];
    let mut counts = vec![0f32; CELLS * CELLS];
    for y in 0..side {
        for x in 0..side {
            let pixel = ((top + y) * width + left + x) * 4;
            let cell = y * CELLS / side * CELLS + x * CELLS / side;
            counts[cell] += 1.0;
            for channel in 0..3 {
                cells[cell * 3 + channel] += f32::from(rgba[pixel + channel]);
            }
        }
    }
    for cell in 0..CELLS * CELLS {
        for channel in 0..3 {
            cells[cell * 3 + channel] /= counts[cell].max(1.0);
        }
    }
    Some(cells)
}

pub fn cells_look_alike(first: &[f32], second: &[f32]) -> bool {
    !first.is_empty()
        && first.len() == second.len()
        && first.iter().zip(second).all(|(a, b)| (*a - *b).abs() < ALIKE_UNDER as f32)
}

// ---------------------------------------------------------------------------
// The flight — production `GridFlight` minus the iced handle, with
// reduced-motion as a parameter.
// ---------------------------------------------------------------------------

/// One compositor-style shared-card flight. Rect interpolation is sampled
/// from the upstream spring.
pub struct Flight {
    pub source: MorphCard,
    pub target: MorphRect,
    pub back: bool,
    pub started: Instant,
    pub landed_at: Option<Instant>,
    pub reduced_motion: bool,
}

impl Flight {
    pub fn new(source: MorphCard, target: MorphRect, back: bool, reduced_motion: bool) -> Self {
        Self { source, target, back, started: Instant::now(), landed_at: None, reduced_motion }
    }

    pub fn progress(&self, now: Instant) -> f32 {
        if self.reduced_motion {
            return 1.0;
        }
        flight_progress((now.saturating_duration_since(self.started).as_secs_f32() * 1000.0 / FLIGHT_MS).min(1.0))
    }

    pub fn rect(&self, now: Instant) -> MorphRect {
        self.source.rect.lerp(self.target, self.progress(now))
    }

    pub fn step(&mut self, now: Instant) {
        if self.reduced_motion {
            self.landed_at = Some(now);
            return;
        }
        if self.landed_at.is_none() && now.saturating_duration_since(self.started).as_secs_f32() * 1000.0 >= FLIGHT_MS {
            self.landed_at = Some(now);
        }
    }

    pub fn alive(&self, now: Instant) -> bool {
        if self.reduced_motion {
            return false;
        }
        self.landed_at.map_or(true, |at| now.saturating_duration_since(at).as_secs_f32() * 1000.0 < HANDOVER_MS)
    }

    pub fn opacity(&self, now: Instant) -> f32 {
        self.landed_at
            .map_or(1.0, |at| 1.0 - (now.saturating_duration_since(at).as_secs_f32() * 1000.0 / HANDOVER_MS).min(1.0))
    }
}

/// The turn handover's perspective: upstream puts the stand-in and the hero
/// each "in a box with `perspective`" — the grid card boxes' 1200px (GridView).
pub const MORPH_TURN_PERSPECTIVE_PX: f32 = 1200.0;

/// The stand-in's rotateY at `progress` through its turn-away — upstream
/// `rotate: ['y 0deg', 'y 90deg']` over TURN_AWAY_MS on cubic-bezier(0.4, 0, 1, 1).
pub fn turn_away_angle(progress: f32) -> f32 {
    let eased = crate::collection::framer_cubic_bezier(0.4, 0.0, 1.0, 1.0, progress.clamp(0.0, 1.0) as f64);
    (eased as f32) * std::f32::consts::FRAC_PI_2
}

/// The carrier's rotateY while it may still draw — past edge-on (progress 0.5, where the
/// turn-away passes 45° and the card face rotates away from the viewer) the carrier must not
/// draw at all, so the angle is None. Test-documented in slice3: 0.25 draws, 0.5 does not.
pub fn turn_squeeze(progress: f32) -> Option<f32> {
    (progress < 0.5).then(|| turn_away_angle(progress))
}

/// The hero's rotateY at `progress` through its turn-in — upstream
/// `rotate: ['y -90deg', 'y 0deg']` over TURN_IN_MS on cubic-bezier(0.22, 1, 0.36, 1).
pub fn turn_in_angle(progress: f32) -> f32 {
    let eased = crate::collection::framer_cubic_bezier(0.22, 1.0, 0.36, 1.0, progress.clamp(0.0, 1.0) as f64);
    -(1.0 - eased as f32) * std::f32::consts::FRAC_PI_2
}

// ---------------------------------------------------------------------------
// The carrier overlay as rune elements — production `FlightOverlay::draw`'s
// piece structure: shell frame behind, cover clipped in the card rect,
// title underneath. Painter order inside one absolutely-positioned layer.
// ---------------------------------------------------------------------------

use rune::{Color, El, Pixels, TextStyle, el, text};

/// What the overlay draws at one instant. All geometry comes from the ported
/// flight math; the piece offsets (−10/−12/+20/+24 shell inflation, radius+4,
/// title at rect.bottom + 10 scaled by the width ratio) are production
/// verbatim.
pub fn flight_overlay(
    key: &'static str,
    flight: &Flight,
    now: Instant,
    cover: Option<&Pixels>,
    target_url: Option<&str>,
    ink: Color,
) -> Option<El> {
    // The carrier exists only while the flight is alive — production's shell
    // drops the overlay on the same condition before draw ever runs.
    if !flight.alive(now) {
        return None;
    }
    let opacity = flight.opacity(now);
    if opacity <= 0.0 {
        return None;
    }
    // Upstream the carrier never rotates: once landed it only dissolves over
    // the destination (`[{opacity: 1}, {opacity: 0}]` over HANDOVER_MS). The
    // turn belongs to the destination page's stand-in/hero pair, which the
    // collection surface renders — the overlay just fades.
    let rect = flight.rect(now);
    let radius = flight.source.radius.max(2.0);

    // Frame piece: the card's shell travels independently behind its picture.
    let shell = el()
        .key("flight_shell")
        .absolute(rect.x - 10.0, rect.y - 12.0)
        .w(rect.width + 20.0)
        .h(rect.height + 24.0)
        .radius(radius + 4.0)
        .fill(Color { a: 0.48 * opacity, ..ink })
        .border(1.2, Color { a: 0.35 * opacity, ..Color::WHITE });

    // Cover piece: the picture clipped in the card rect, or the ink tint
    // fallback production draws while no handle exists.
    let cover_piece = if let Some(pixels) = cover {
        el().key("flight_cover").absolute(rect.x, rect.y).w(rect.width).h(rect.height).radius(radius).clip_rounded(radius).pixels(pixels)
    } else {
        el()
            .key("flight_cover")
            .absolute(rect.x, rect.y)
            .w(rect.width)
            .h(rect.height)
            .radius(radius)
            .fill(Color { a: 0.24 * opacity, ..ink })
    };

    let mut layer = el().key(key).absolute(0.0, 0.0).w_full().h_full().opacity(opacity).child(shell).child(cover_piece);

    // Title piece: scales with the card's width ratio, production floor 8.
    if let Some(title) = flight.source.title.as_deref().filter(|title| !title.is_empty()) {
        let size = (14.0 * (rect.width / flight.source.rect.width.max(1.0))).max(8.0);
        layer = layer.child(
            el()
                .key("flight_title")
                .absolute(rect.x + 10.0, rect.y + rect.height + 10.0)
                .child(text(title).font(TextStyle::new(size, 400.0)).color(Color { a: opacity, ..Color::WHITE })),
        );
    }
    Some(layer)
}
