//! The stand-in handover's readiness state machine, ported verbatim from
//! upstream `standInHandover.ts` (`handOverStandIn`). Everything DOM- or
//! animation-bound upstream evaporates here: the host owns the elements, the
//! picture-loading events and the drawn turn. What this machine keeps is the
//! exact decision logic of WHEN the stand-in begins to give way:
//!
//! - the turn waits for four things: the flight has landed (`land` plus
//!   `GIVES_WAY_AFTER_MS`), the hero's picture has loaded or failed (or the
//!   `PICTURE_WAIT_MS` deadline), and the likeness verdict is in (or the
//!   `LIKENESS_WAIT_MS` brief wait after the picture settles);
//! - a likeness verdict that arrives late is still heeded for as long as the
//!   stand-in has not begun to give way, because the flight may land later
//!   than the wait — upstream heeds the promise while `stage === 'waiting'`;
//! - `cancel` before the start leaves nothing armed.
//!
//! When `poll` first answers `Start`, the host measures the two cards and
//! resolves the kind with `morph::handover_kind`, passing
//! `shows_same_picture()`. All deadlines are pump-driven instants, matching
//! the port's timer pattern.

use std::time::Instant;

use crate::morph::{HANDOVER_MS, LIKENESS_WAIT_MS, PICTURE_WAIT_MS, same_artwork};

/// The stand-in gives way this long after the flight to it has landed: half
/// the carrier's dissolve.
pub const GIVES_WAY_AFTER_MS: f32 = HANDOVER_MS / 2.0;
// The turn/fade durations themselves live in `morph` (TURN_AWAY_MS,
// TURN_IN_MS, FADE_OVER_HERO_MS, FADE_ALONE_MS) where the port first put them.
pub use crate::morph::{FADE_ALONE_MS, FADE_OVER_HERO_MS, TURN_AWAY_MS, TURN_IN_MS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverStage {
    Waiting,
    Leaving,
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverPoll {
    /// Nothing new.
    Pending,
    /// The readiness conditions are all met for the first time: the stand-in
    /// begins to give way NOW. Answered exactly once.
    Start,
}

/// The readiness machine of one stand-in/hero pair.
#[derive(Debug, Clone)]
pub struct HandoverReadiness {
    stage: HandoverStage,
    has_landed: bool,
    landing_fires_at: Option<Instant>,
    picture_settled: bool,
    picture_deadline_at: Option<Instant>,
    likeness_known: bool,
    shows_same_picture: bool,
    likeness_deadline_at: Option<Instant>,
}

impl HandoverReadiness {
    /// Constructed in the commit that mounts the hero. `has_picture` is
    /// whether the hero carries a picture element at all, `picture_complete`
    /// whether that picture has already loaded or failed (the DOM `complete`
    /// semantics upstream reads). `flown`/`own` are the picture addresses of
    /// the stand-in and the hero.
    pub fn new(has_picture: bool, picture_complete: bool, flown: Option<&str>, own: Option<&str>, now: Instant) -> Self {
        let picture_settled = !has_picture || picture_complete;
        let shows_same_picture = same_artwork(flown, own);
        let likeness_known = shows_same_picture || flown.is_none() || own.is_none();
        let mut machine = Self {
            stage: HandoverStage::Waiting,
            has_landed: false,
            landing_fires_at: None,
            picture_settled,
            // The hero's picture is waited for this long at most, from the
            // hero's coming — and only where there is one to wait for.
            picture_deadline_at: (has_picture && !picture_settled).then_some(now),
            likeness_known,
            shows_same_picture,
            likeness_deadline_at: None,
        };
        // With the picture already settled there is nothing to wait for
        // first: the brief likeness wait is armed at once.
        if picture_settled {
            machine.arm_likeness_deadline(now);
        }
        machine
    }

    fn arm_likeness_deadline(&mut self, now: Instant) {
        if !self.likeness_known && self.likeness_deadline_at.is_none() {
            self.likeness_deadline_at = Some(now);
        }
    }

    /// The flight to the stand-in has landed. Said again, it changes nothing.
    pub fn land(&mut self, now: Instant) {
        if self.stage != HandoverStage::Waiting || self.landing_fires_at.is_some() {
            return;
        }
        self.landing_fires_at = Some(now);
    }

    /// The hero's picture has loaded, or failed — the DOM `complete` sense.
    pub fn picture_settled(&mut self, now: Instant) {
        if self.stage != HandoverStage::Waiting || self.picture_settled {
            return;
        }
        self.picture_settled = true;
        self.picture_deadline_at = None;
        self.arm_likeness_deadline(now);
    }

    /// The verdict of the pictures' own comparison. Heeded for as long as the
    /// stand-in has not begun to give way, also once it is no longer waited
    /// for — the flight may land later than that.
    pub fn likeness_resolved(&mut self, alike: bool) {
        if self.stage != HandoverStage::Waiting {
            return;
        }
        self.shows_same_picture = alike;
        self.likeness_known = true;
    }

    /// Ends a handover that is not over: nothing is left armed.
    pub fn cancel(&mut self) {
        if self.stage == HandoverStage::Over {
            return;
        }
        self.stage = HandoverStage::Over;
        self.landing_fires_at = None;
        self.picture_deadline_at = None;
        self.likeness_deadline_at = None;
    }

    /// Called once the handover has fully run out upstream (`onSettled`); the
    /// machine only models up to the start, so this is informational.
    pub fn finish(&mut self) {
        self.stage = HandoverStage::Over;
    }

    /// The likeness verdict as it currently stands — what the host passes to
    /// `handover_kind` when the start fires.
    pub fn shows_same_picture(&self) -> bool {
        self.shows_same_picture
    }

    pub fn stage(&self) -> HandoverStage {
        self.stage
    }

    /// Advances the pump-driven deadlines. Answers `Start` exactly once: the
    /// first poll at which the flight has landed, the picture is settled and
    /// the likeness is known.
    pub fn poll(&mut self, now: Instant) -> HandoverPoll {
        if self.stage != HandoverStage::Waiting {
            return HandoverPoll::Pending;
        }
        if let Some(armed) = self.landing_fires_at {
            if now.saturating_duration_since(armed).as_secs_f32() * 1000.0 >= GIVES_WAY_AFTER_MS {
                self.has_landed = true;
                self.landing_fires_at = None;
            }
        }
        if let Some(deadline) = self.picture_deadline_at {
            if now.saturating_duration_since(deadline).as_millis() >= PICTURE_WAIT_MS {
                self.picture_deadline_at = None;
                self.picture_settled = true;
                self.arm_likeness_deadline(now);
            }
        }
        if let Some(deadline) = self.likeness_deadline_at {
            if now.saturating_duration_since(deadline).as_millis() >= LIKENESS_WAIT_MS {
                self.likeness_deadline_at = None;
                self.likeness_known = true;
            }
        }
        if self.has_landed && self.picture_settled && self.likeness_known {
            self.stage = HandoverStage::Leaving;
            return HandoverPoll::Start;
        }
        HandoverPoll::Pending
    }
}
