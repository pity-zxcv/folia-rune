use crate::{HifiClock, HifiClockSync, MAX_EXTRAPOLATION_SEC};

#[derive(Clone, Debug)]
pub struct ExternalClockSync {
    pub position_sec: f64,
    pub sample_position_sec: Option<f64>,
    pub paused: bool,
    pub duration_sec: Option<Option<f64>>,
    pub now_ms: f64,
    pub hold_backward: bool,
}

pub struct ExternalClock {
    clock: HifiClock,
    floor: Option<f64>,
    previous_sample: Option<(f64, bool)>,
}

impl Default for ExternalClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalClock {
    pub fn new() -> Self {
        Self { clock: HifiClock::new(), floor: None, previous_sample: None }
    }

    pub fn read(&self, now_ms: f64) -> f64 {
        self.clock.read(now_ms).max(self.floor.unwrap_or(0.0))
    }

    pub fn sync(&mut self, update: ExternalClockSync) {
        let raw_position = update.sample_position_sec.unwrap_or(update.position_sec);
        if update.hold_backward
            && self
                .previous_sample
                .is_some_and(|(position, paused)| position == raw_position && paused == update.paused)
        {
            if let Some(duration) = update.duration_sec {
                self.set_duration(duration);
            }
            return;
        }
        self.previous_sample = Some((raw_position, update.paused));
        let now_ms = update.now_ms;
        let shown = self.read(now_ms);
        self.clock.sync(HifiClockSync {
            position_sec: update.position_sec,
            paused: update.paused,
            duration_sec: update.duration_sec,
            now_ms,
            hold_backward: false,
        });
        let sampled = self.clock.read(now_ms);
        let duration = self.clock.state().duration_sec;
        let bounded_shown = duration.map_or(shown, |duration| shown.min(duration));
        let lag = bounded_shown - sampled;
        self.floor = (update.hold_backward && lag > 0.0 && lag <= 2.0 * MAX_EXTRAPOLATION_SEC).then_some(bounded_shown);
    }

    pub fn set_duration(&mut self, duration: Option<f64>) {
        self.clock.set_duration(duration);
        if let (Some(floor), Some(duration)) = (self.floor, duration) {
            if duration.is_finite() && duration > 0.0 {
                self.floor = Some(floor.min(duration));
            }
        }
    }
}
