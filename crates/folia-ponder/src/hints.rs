//! `services/ponder/loopShuffleHint.ts` pure core verbatim: the rapid-press streak that decides
//! when the "looking for shuffle?" hint may appear. The timer/storage/status-gating half is
//! host-level presentation and stays with the shell.

/// Gap beyond which two presses no longer count as a streak; counting restarts.
pub const MAX_PRESS_GAP_MS: u64 = 1500;
pub const PRESSES_TO_TRIGGER: u64 = 3;
/// The hint shows at most twice per lifetime: someone still pressing after two is not looking.
pub const MAX_HINT_SHOWS: u64 = 2;
pub const HINT_DURATION_MS: u64 = 8000;
pub const HINT_COUNT_STORAGE_KEY: &str = "folia_loop_shuffle_hint_count";
/// `hold/ponderHoldProgress.ts`: the long-press duration entering Ponder. The progress feedback
/// is functional, not decorative, so it never reads reduced motion.
pub const PONDER_HOLD_DURATION_MS: u64 = 400;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopPressStreak {
    pub count: u64,
    pub last_at: f64,
}

impl LoopPressStreak {
    pub fn fresh() -> Self {
        Self { count: 0, last_at: f64::NEG_INFINITY }
    }
}

/// Record one press, returning the new streak state and whether this press completes the count.
/// After completing, counting restarts from zero.
pub fn advance_loop_press_streak(streak: LoopPressStreak, now: f64) -> (LoopPressStreak, bool) {
    let count = if now - streak.last_at <= MAX_PRESS_GAP_MS as f64 { streak.count + 1 } else { 1 };
    if count >= PRESSES_TO_TRIGGER {
        (LoopPressStreak { count: 0, last_at: now }, true)
    } else {
        (LoopPressStreak { count, last_at: now }, false)
    }
}
