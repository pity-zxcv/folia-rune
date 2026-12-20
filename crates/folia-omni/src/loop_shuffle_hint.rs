// Pure press-streak math for the loop/shuffle hint.

use serde::{Deserialize, Serialize};

pub const HINT_COUNT_STORAGE_KEY: &str = "folia_loop_shuffle_hint_count";
pub const PRESSES_TO_TRIGGER: u32 = 3;
pub const MAX_PRESS_GAP_MS: f64 = 1500.0;
pub const MAX_HINT_SHOWS: u32 = 2;
pub const HINT_DURATION_MS: u32 = 8000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopPressStreak {
    pub count: u32,
    pub last_at: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopPressAdvance {
    pub streak: LoopPressStreak,
    pub triggered: bool,
}

/// Record one press. Reaching the trigger count resets the streak.
pub fn advance_loop_press_streak(streak: LoopPressStreak, now: f64) -> LoopPressAdvance {
    let count = if now - streak.last_at <= MAX_PRESS_GAP_MS { streak.count + 1 } else { 1 };
    if count >= PRESSES_TO_TRIGGER {
        LoopPressAdvance { streak: LoopPressStreak { count: 0, last_at: now }, triggered: true }
    } else {
        LoopPressAdvance { streak: LoopPressStreak { count, last_at: now }, triggered: false }
    }
}
