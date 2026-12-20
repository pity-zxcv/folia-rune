//! Hover-dwell probe state machine behind `usePonderHoverProbe`.

use crate::ponder_hint_gate::should_offer_ponder_hint;
use std::collections::HashSet;

pub const PONDER_HOVER_DELAY_MS: f64 = 600.0;

#[derive(Clone, Debug, PartialEq)]
pub enum PonderHoverOutput {
    WriteHovered(Option<String>),
    PumpPointer { x: f64, y: f64 },
    StartPumping,
    StopPumping,
}

#[derive(Clone, Debug)]
struct ActiveHoverTarget {
    id: String,
    deadline: f64,
}

#[derive(Clone, Debug)]
pub struct PonderHoverProbe {
    now_ms: f64,
    target: Option<ActiveHoverTarget>,
    timer_pending: bool,
    supports_fine_pointer: bool,
}

pub struct PonderHoverGateInput<'a> {
    pub visibility: &'a str,
    pub seen_ids: &'a HashSet<String>,
    pub has_blocking_window: bool,
    pub is_inside_blocking_window: bool,
}

impl Default for PonderHoverProbe {
    fn default() -> Self {
        Self { now_ms: 0.0, target: None, timer_pending: false, supports_fine_pointer: true }
    }
}

impl PonderHoverProbe {
    /// Media-query updates affect only future entry gates; a timer already running is not
    /// re-gated against pointer fineness when it fires.
    pub fn set_fine_pointer(&mut self, fine: bool) {
        self.supports_fine_pointer = fine;
    }

    fn reset(&mut self) -> Vec<PonderHoverOutput> {
        self.target = None;
        self.timer_pending = false;
        vec![PonderHoverOutput::WriteHovered(None), PonderHoverOutput::StopPumping]
    }

    /// `target_id` is the already-resolved most-specific ponder target under the pointer. DOM hit
    /// testing and target-definition lookup are host boundaries; availability is re-read at fire time.
    #[allow(clippy::too_many_arguments)]
    pub fn pointer_over(
        &mut self,
        target_id: Option<&str>,
        target_available: bool,
        gate: PonderHoverGateInput<'_>,
        x: f64,
        y: f64,
    ) -> Vec<PonderHoverOutput> {
        let Some(target_id) = target_id else {
            if self.target.is_some() {
                return self.reset();
            }
            return Vec::new();
        };
        if self.target.as_ref().is_some_and(|target| target.id == target_id) {
            return Vec::new();
        }
        self.target = None;
        self.timer_pending = false;
        let mut out = vec![PonderHoverOutput::WriteHovered(None)];
        let allowed = should_offer_ponder_hint(
            gate.visibility,
            target_id,
            gate.seen_ids,
            gate.has_blocking_window,
            gate.is_inside_blocking_window,
            self.supports_fine_pointer,
        ) && target_available;
        if !allowed {
            out.push(PonderHoverOutput::StopPumping);
            return out;
        }
        self.target =
            Some(ActiveHoverTarget { id: target_id.to_owned(), deadline: self.now_ms + PONDER_HOVER_DELAY_MS });
        self.timer_pending = true;
        out.push(PonderHoverOutput::PumpPointer { x, y });
        out.push(PonderHoverOutput::StartPumping);
        out
    }

    pub fn pointer_move(&mut self, x: f64, y: f64) -> PonderHoverOutput {
        PonderHoverOutput::PumpPointer { x, y }
    }

    /// `next_target_id` is the resolved ponder target of `relatedTarget`, not the raw element id.
    pub fn pointer_out(&mut self, next_target_id: Option<&str>) -> Vec<PonderHoverOutput> {
        if next_target_id.is_some() && next_target_id == self.target.as_ref().map(|target| target.id.as_str()) {
            return Vec::new();
        }
        self.reset()
    }

    pub fn blur(&mut self) -> Vec<PonderHoverOutput> {
        self.reset()
    }

    /// Advances the probe clock. A deadline crossed by this advance fires once, after re-checking
    /// target identity and current availability, exactly as upstream's timeout callback does.
    pub fn advance(&mut self, elapsed_ms: f64, target_still_available: bool) -> Vec<PonderHoverOutput> {
        self.now_ms += elapsed_ms;
        if !self.timer_pending {
            return Vec::new();
        }
        let Some(target) = self.target.clone() else {
            self.timer_pending = false;
            return Vec::new();
        };
        if self.now_ms < target.deadline {
            return Vec::new();
        }
        self.timer_pending = false;
        if self.target.as_ref().is_some_and(|active| active.id == target.id) && target_still_available {
            vec![PonderHoverOutput::WriteHovered(Some(target.id))]
        } else {
            Vec::new()
        }
    }
}
