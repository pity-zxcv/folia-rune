//! `components/ponder/ponderMotion.ts` and `surfaces/ponderTimelineSeek.ts` verbatim: the motion
//! vocabulary of Ponder's own interface (four durations, three easings, the reduced-motion
//! mapping) and the rewind-to-zero timeline seek semantics.

/// Milliseconds.
pub mod ponder_motion {
    /// Hover, a press, something leaving.
    pub const QUICK: u64 = 120;
    /// A text or an icon changing, a small thing appearing.
    pub const BASE: u64 = 200;
    /// A layer, a window or a part arriving.
    pub const ENTER: u64 = 280;
    /// Something travelling from one place to another: the focus frame, a selection, a segment.
    pub const MOVE: u64 = 420;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PonderDuration {
    Quick,
    Base,
    Enter,
    Move,
}

impl PonderDuration {
    pub fn millis(self) -> u64 {
        match self {
            Self::Quick => ponder_motion::QUICK,
            Self::Base => ponder_motion::BASE,
            Self::Enter => ponder_motion::ENTER,
            Self::Move => ponder_motion::MOVE,
        }
    }
}

pub type CubicBezier = [f64; 4];

/// `modal/settings/kit/motion.ts` `KIT_EASE.out`: leaves fast and settles softly.
pub const KIT_EASE_OUT: CubicBezier = [0.22, 1.0, 0.36, 1.0];

/// The third easing is linear: for what shows time, and for everything when motion is reduced.
pub mod ponder_ease {
    use super::CubicBezier;
    /// Arrive and settle: the curve of the app's overlays and of the settings kit.
    pub const ARRIVE: CubicBezier = super::KIT_EASE_OUT;
    /// Travel: even at both ends.
    pub const TRAVEL: CubicBezier = [0.65, 0.0, 0.35, 1.0];
}

/// How far a text or a small part rises as it comes in, px.
pub const PONDER_RISE_PX: f64 = 6.0;

/// A duration as it runs now: reduced motion shortens fades to the quick time and makes travel instant.
pub fn ponder_ms(duration: PonderDuration, calm: bool) -> u64 {
    if !calm {
        return duration.millis();
    }
    if duration == PonderDuration::Move {
        0
    } else {
        ponder_motion::QUICK
    }
}

pub fn bezier(points: CubicBezier) -> String {
    format!("cubic-bezier({}, {}, {}, {})", points[0], points[1], points[2], points[3])
}

#[derive(Debug, Clone, PartialEq)]
pub struct PonderMotionTokens {
    pub dur_quick: String,
    pub dur_base: String,
    pub dur_enter: String,
    pub dur_move: String,
    pub ease_arrive: String,
    pub ease_travel: String,
    pub rise: String,
}

/// The vocabulary as CSS variables, for the root of a Ponder layer.
pub fn ponder_motion_tokens(calm: bool) -> PonderMotionTokens {
    PonderMotionTokens {
        dur_quick: format!("{}ms", ponder_ms(PonderDuration::Quick, calm)),
        dur_base: format!("{}ms", ponder_ms(PonderDuration::Base, calm)),
        dur_enter: format!("{}ms", ponder_ms(PonderDuration::Enter, calm)),
        dur_move: format!("{}ms", ponder_ms(PonderDuration::Move, calm)),
        ease_arrive: if calm { "linear".to_owned() } else { bezier(ponder_ease::ARRIVE) },
        ease_travel: if calm { "linear".to_owned() } else { bezier(ponder_ease::TRAVEL) },
        rise: if calm { "0px".to_owned() } else { format!("{PONDER_RISE_PX}px") },
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PonderEase {
    Arrive,
    Travel,
}

impl PonderEase {
    pub fn bezier(self) -> CubicBezier {
        match self {
            Self::Arrive => ponder_ease::ARRIVE,
            Self::Travel => ponder_ease::TRAVEL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PonderTransitionEase {
    Linear,
    Bezier(CubicBezier),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PonderTransition {
    pub duration: f64,
    pub ease: PonderTransitionEase,
}

/// A framer-motion transition of the vocabulary.
pub fn ponder_transition(duration: PonderDuration, calm: bool, ease: PonderEase) -> PonderTransition {
    PonderTransition {
        duration: ponder_ms(duration, calm) as f64 / 1000.0,
        ease: if calm { PonderTransitionEase::Linear } else { PonderTransitionEase::Bezier(ease.bezier()) },
    }
}

/// `overlayEntranceMotion.ts` verbatim: the shapes a Ponder layer borrows.
pub mod overlay_entrance {
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct PanelShape {
        pub initial_opacity: f64,
        pub initial_y: f64,
        pub initial_scale: f64,
        pub exit_opacity: f64,
        pub exit_y: f64,
        pub exit_scale: f64,
    }

    /// Full motion: the panel rises and settles.
    pub const PANEL: PanelShape = PanelShape {
        initial_opacity: 0.0,
        initial_y: 18.0,
        initial_scale: 0.985,
        exit_opacity: 0.0,
        exit_y: 12.0,
        exit_scale: 0.99,
    };

    /// Reduced motion degenerates the content layer to a pure fade.
    pub const PANEL_CALM: PanelShape = PanelShape {
        initial_opacity: 0.0,
        initial_y: 0.0,
        initial_scale: 1.0,
        exit_opacity: 0.0,
        exit_y: 0.0,
        exit_scale: 1.0,
    };

    pub fn panel_for(calm: bool) -> PanelShape {
        if calm {
            PANEL_CALM
        } else {
            PANEL
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PonderSwapMotion {
    pub enter_y: f64,
    pub exit_y: f64,
    pub enter: PonderTransition,
    pub exit: PonderTransition,
}

/// A text or a list giving way to the next one: the old one leaves upward in the quick time,
/// then the new one rises in.
pub fn ponder_swap_motion(calm: bool) -> PonderSwapMotion {
    PonderSwapMotion {
        enter_y: if calm { 0.0 } else { PONDER_RISE_PX },
        exit_y: if calm { 0.0 } else { -4.0 },
        enter: ponder_transition(PonderDuration::Enter, calm, PonderEase::Arrive),
        exit: ponder_transition(PonderDuration::Quick, calm, PonderEase::Arrive),
    }
}

/// How a Ponder layer comes over the app and leaves: arriving in the enter time and leaving in
/// the base time.
pub fn ponder_layer_motion(calm: bool) -> (PonderTransition, PonderTransition, overlay_entrance::PanelShape) {
    (
        ponder_transition(PonderDuration::Enter, calm, PonderEase::Arrive),
        ponder_transition(PonderDuration::Base, calm, PonderEase::Arrive),
        overlay_entrance::panel_for(calm),
    )
}

/// `ponderTimelineSeek.ts` verbatim: seeking backwards must first rewind to zero, because
/// anime.js skips finished segments when travelling backwards and a later segment does not write
/// its property until it starts — the property keeps whatever the pre-seek frame had (the focus
/// frame stuck on the later target, the cursor at the later step's landing). Rewinding writes
/// every property's first segment, after which forward seeking writes each in order.
///
/// The pure decision: given the timeline's current iteration time and the target, whether the
/// zero-rewind is required before the seek.
pub fn seek_requires_rewind(iteration_current_time_ms: f64, at_ms: f64) -> bool {
    at_ms < iteration_current_time_ms
}
