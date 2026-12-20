use serde_json::{Value, json};

pub const MAX_EXTRAPOLATION_SEC: f64 = 1.0;
pub const MAX_HELD_LAG_SEC: f64 = MAX_EXTRAPOLATION_SEC;

#[derive(Clone, Debug)]
pub struct HifiClockState {
    pub base_sec: f64,
    pub started_at_ms: Option<f64>,
    pub paused: bool,
    pub duration_sec: Option<f64>,
    pub floor_sec: Option<f64>,
}

impl HifiClockState {
    pub fn to_json(&self) -> Value {
        json!({
            "baseSec": self.base_sec,
            "startedAtMs": self.started_at_ms,
            "paused": self.paused,
            "durationSec": self.duration_sec,
            "floorSec": self.floor_sec,
        })
    }
}

#[derive(Clone, Debug)]
pub struct HifiClockSync {
    pub position_sec: f64,
    pub paused: bool,
    /// Outer `None` means the field was omitted; `Some(None)` means explicit null/unknown.
    pub duration_sec: Option<Option<f64>>,
    pub now_ms: f64,
    pub hold_backward: bool,
}

fn normalize_duration(duration_sec: Option<f64>) -> Option<f64> {
    duration_sec.filter(|duration| duration.is_finite() && *duration > 0.0)
}

fn clamp_to_duration(time_sec: f64, duration_sec: Option<f64>) -> f64 {
    let non_negative = time_sec.max(0.0);
    duration_sec.map_or(non_negative, |duration| non_negative.min(duration))
}

pub struct HifiClock {
    state: HifiClockState,
}

impl Default for HifiClock {
    fn default() -> Self {
        Self::new()
    }
}

impl HifiClock {
    pub fn new() -> Self {
        Self {
            state: HifiClockState {
                base_sec: 0.0,
                started_at_ms: None,
                paused: true,
                duration_sec: None,
                floor_sec: None,
            },
        }
    }

    fn extrapolate(&self, now_ms: f64) -> f64 {
        let Some(started_at_ms) = self.state.started_at_ms else { return self.state.base_sec };
        let elapsed_sec = ((now_ms - started_at_ms) / 1000.0).max(0.0).min(MAX_EXTRAPOLATION_SEC);
        self.state.base_sec + elapsed_sec
    }

    pub fn read(&self, now_ms: f64) -> f64 {
        let time_sec = self.extrapolate(now_ms);
        clamp_to_duration(self.state.floor_sec.map_or(time_sec, |floor| time_sec.max(floor)), self.state.duration_sec)
    }

    pub fn sync(&mut self, update: HifiClockSync) {
        let next_duration = update.duration_sec.map_or(self.state.duration_sec, normalize_duration);
        let safe_position = if update.position_sec.is_finite() { update.position_sec } else { 0.0 };
        let base_sec = clamp_to_duration(safe_position, next_duration);
        let mut floor_sec = None;
        if update.hold_backward && !update.paused && !self.state.paused {
            let shown_sec = self.read(update.now_ms);
            let lag_sec = shown_sec - base_sec;
            if lag_sec > 0.0 && lag_sec <= MAX_HELD_LAG_SEC {
                floor_sec = Some(shown_sec);
            }
        }
        self.state = HifiClockState {
            base_sec,
            started_at_ms: (!update.paused).then_some(update.now_ms),
            paused: update.paused,
            duration_sec: next_duration,
            floor_sec,
        };
    }

    pub fn set_duration(&mut self, duration_sec: Option<f64>) {
        self.state.duration_sec = normalize_duration(duration_sec);
    }

    pub fn state(&self) -> HifiClockState {
        self.state.clone()
    }
}
