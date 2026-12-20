//! Port of the axis-switch state machine inside `useBravaisSeam.ts` —
//! setAnchor / beginAxisSwitch / finishAxisSwitch / openOnNewAxis. The
//! tweens, DOM focus and rendering are host concerns; this machine decides
//! what happens when the seam's anchor or target axis changes, including
//! the close-then-reopen choreography and the layer orchestration's
//! awaitAnchor handoff.

use crate::bravais::{anchor_axis, BravaisAnchor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisSwitchPhase {
    /// The opening is closing on the old axis.
    Closing,
    /// Closed, content swapped; waiting for the orchestration's anchor.
    Waiting,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AxisSwitch {
    /// The anchor to adopt when the close lands; None = plan one then.
    pub anchor: Option<BravaisAnchor>,
    /// The opening width the anchor was planned for.
    pub plan_width: f64,
    /// The anchor was planned as a poster opening.
    pub poster: bool,
    pub phase: AxisSwitchPhase,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeamAxisMachine {
    pub switch: Option<AxisSwitch>,
    /// The layer orchestration asked to supply the anchor after closing.
    pub await_anchor: bool,
}

/// What the host must do in response to an event.
#[derive(Debug, Clone, PartialEq)]
pub enum SeamAxisAction {
    /// Adopt the anchor immediately (frame state + React state).
    ApplyAnchor(BravaisAnchor),
    /// Tween the opening width from→to; when `then_finish` the close
    /// completion runs finishAxisSwitch.
    AnimateWidth { from: f64, to: f64, then_finish: bool },
    /// Closed on the new axis: adopt content+anchor (when Some) and open
    /// to the latest target width from 0.
    OpenOnNewAxis(Option<BravaisAnchor>),
    /// Re-plan the anchor for the new width/poster because the pending
    /// anchor was planned for another opening: host runs planOpening and
    /// tweens the camera, then OpenOnNewAxis with the result.
    ReplanForWidth { anchor: BravaisAnchor },
    /// The target reverted to the current axis mid-close: cancel, adopt
    /// the anchor and tween the opening back to the target width.
    CancelSwitch { anchor: BravaisAnchor, from: f64, to: f64 },
    /// Nothing.
    Nothing,
}

/// The machine's inputs beyond its own state.
#[derive(Debug, Clone, Copy)]
pub struct SeamAxisContext {
    /// The target axis the seam content wants (None = folded).
    pub target_axis: Option<char>,
    /// The frame state's current anchor axis.
    pub current_axis: Option<char>,
    /// The current opening width.
    pub open_width: f64,
    /// The latest target width.
    pub target_width: f64,
    /// The target content is a poster.
    pub target_is_poster: bool,
}

impl SeamAxisMachine {
    /// setAnchor — adopt, defer, or start/cancel a switch.
    ///
    /// Upstream rules: waiting + matching-or-folded target adopts immediately
    /// (folded applies without opening); closing + matching target records
    /// the anchor for later; target reverted to the current axis cancels the
    /// switch and tweens back open; otherwise a differing axis with the seam
    /// open starts the switch, anything else applies directly.
    pub fn set_anchor(&mut self, next: BravaisAnchor, ctx: &SeamAxisContext) -> SeamAxisAction {
        let next_axis = anchor_axis(&next);
        if let Some(switch) = self.switch.clone() {
            if switch.phase == AxisSwitchPhase::Waiting {
                let matches = ctx.target_axis.is_none()
                    || (next_axis.is_some() && next_axis == ctx.target_axis);
                if matches {
                    self.switch = None;
                    if ctx.target_axis.is_none() {
                        self.await_anchor = false;
                        return SeamAxisAction::ApplyAnchor(next);
                    }
                    return SeamAxisAction::OpenOnNewAxis(Some(next));
                }
                return SeamAxisAction::Nothing;
            }
            // Closing.
            let wanted_matches_new = ctx.target_axis.is_none()
                || (next_axis.is_some() && next_axis == ctx.target_axis && next_axis != ctx.current_axis);
            if wanted_matches_new {
                self.keep_pending_anchor(next, ctx);
                return SeamAxisAction::Nothing;
            }
            if ctx.target_axis == ctx.current_axis {
                // The target reverted: cancel the switch, tween back open.
                self.switch = None;
                self.await_anchor = false;
                return SeamAxisAction::CancelSwitch {
                    anchor: next,
                    from: ctx.open_width,
                    to: ctx.target_width,
                };
            }
            return SeamAxisAction::Nothing;
        }
        if next_axis.is_some()
            && ctx.current_axis.is_some()
            && next_axis != ctx.current_axis
            && ctx.open_width >= 0.5
        {
            return self.begin_axis_switch(Some(next), ctx);
        }
        self.await_anchor = false;
        SeamAxisAction::ApplyAnchor(next)
    }

    /// keepPendingAnchor — record an anchor mid-switch with the opening it
    /// was planned for.
    pub fn keep_pending_anchor(&mut self, next: BravaisAnchor, ctx: &SeamAxisContext) {
        if let Some(switch) = self.switch.as_mut() {
            switch.anchor = Some(next);
            switch.plan_width = ctx.target_width;
            switch.poster = ctx.target_is_poster;
        }
    }

    /// beginAxisSwitch — close on the old axis; if already closing only the
    /// pending anchor updates.
    pub fn begin_axis_switch(&mut self, next: Option<BravaisAnchor>, ctx: &SeamAxisContext) -> SeamAxisAction {
        if let Some(switch) = self.switch.as_mut() {
            if switch.phase == AxisSwitchPhase::Closing {
                if let Some(next) = next {
                    self.keep_pending_anchor(next, ctx);
                }
                return SeamAxisAction::Nothing;
            }
        }
        self.switch = Some(AxisSwitch {
            anchor: next,
            plan_width: ctx.target_width,
            poster: ctx.target_is_poster,
            phase: AxisSwitchPhase::Closing,
        });
        SeamAxisAction::AnimateWidth {
            from: ctx.open_width,
            to: 0.0,
            then_finish: true,
        }
    }

    /// finishAxisSwitch — the close landed. Returns the action plus whether
    /// the machine now waits for the orchestration's anchor (the host must
    /// then supply it through set_anchor). `replannable` inputs tell it how
    /// to treat the pending anchor: same-axis anchors are reused, replanned
    /// when the opening they were planned for changed.
    pub fn finish_axis_switch(&mut self, ctx: &SeamAxisContext) -> SeamAxisAction {
        let Some(pending) = self.switch.take() else {
            return SeamAxisAction::Nothing;
        };
        if ctx.target_axis.is_none() {
            // Folded mid-switch: adopt the given anchor, no reopening.
            return SeamAxisAction::OpenOnNewAxis(pending.anchor);
        }
        let poster = ctx.target_is_poster;
        let width = ctx.target_width;
        let mut next = pending
            .anchor
            .filter(|anchor| anchor_axis(anchor) == ctx.target_axis);
        if let Some(anchor) = next {
            if width > 0.0 && (pending.plan_width != width || pending.poster != poster) {
                // Planned for another opening: the host re-plans.
                self.switch = None;
                let _ = anchor;
                return SeamAxisAction::ReplanForWidth { anchor };
            }
        }
        if next.is_none() && ctx.target_axis != ctx.current_axis {
            if self.await_anchor {
                self.await_anchor = false;
                self.switch = Some(AxisSwitch {
                    anchor: None,
                    plan_width: width,
                    poster,
                    phase: AxisSwitchPhase::Waiting,
                });
                return SeamAxisAction::Nothing;
            }
            // width > 0: the host plans a fresh opening on the new axis and
            // calls back through open_on_new_axis — modeled as ReplanForWidth
            // with no anchor is not representable, so the machine emits the
            // plan request via OpenOnNewAxis(None) upstream style.
            if width > 0.0 {
                return SeamAxisAction::OpenOnNewAxis(None);
            }
        }
        SeamAxisAction::OpenOnNewAxis(next)
    }

    /// awaitAnchor — the orchestration will supply the anchor after closing.
    pub fn request_await_anchor(&mut self) {
        self.await_anchor = true;
    }

    /// tweenWidth's gate: mid-switch no new tween starts.
    pub fn tweens_width(&self) -> bool {
        self.switch.is_none()
    }
}

/// isAnchorOnScreen's pure geometry half is already ported through
/// `get_seam_geometry`; this is the decision wrapper: the seam is on screen
/// when its 1px-open geometry lands inside the viewport.
pub fn anchor_on_screen(screen_pos: f64, viewport_extent: f64) -> bool {
    screen_pos > 0.0 && screen_pos < viewport_extent
}
