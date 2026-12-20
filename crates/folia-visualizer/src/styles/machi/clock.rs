// Port of machi/engine/clock.ts — the town's single ambient clock: rain, ripples, drips, sign
// flicker, doors all read it. It stops when paused (playback paused, window minimized, static
// mode) freezing the scene into a still picture; a frame advances at most 0.1s so returning
// to the foreground never jumps. Lyric-driven things read song time instead.

/// One frame may advance the ambient clock at most this far.
pub const MAX_STEP_SECONDS: f64 = 0.1;

pub struct MachiClock {
    /// Ambient seconds, advancing only while unpaused.
    pub elapsed: f64,
    /// How far ambient time moved this frame (0 while paused).
    pub delta: f64,
    /// Real time this frame (interface animation like camera recentering ignores pauses).
    pub real_delta: f64,
    pub paused: bool,
    /// The theme's animation intensity multiplies the speed.
    pub time_scale: f64,
    last: f64,
}

impl MachiClock {
    pub fn new() -> Self {
        MachiClock { elapsed: 0.0, delta: 0.0, real_delta: 0.0, paused: false, time_scale: 1.0, last: -1.0 }
    }

    /// Once per frame; `now` is a milliseconds timestamp.
    pub fn tick(&mut self, now: f64) {
        let real = if self.last < 0.0 { 0.0 } else { ((now - self.last) / 1000.0).clamp(0.0, MAX_STEP_SECONDS) };
        self.last = now;
        self.real_delta = real;
        self.delta = if self.paused { 0.0 } else { real * self.time_scale };
        self.elapsed += self.delta;
    }

    /// Restarting the loop after a stop: the stopped stretch never enters the next frame.
    pub fn resync(&mut self) {
        self.last = -1.0;
    }
}

impl Default for MachiClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_freezes_ambient_but_not_real() {
        let mut clock = MachiClock::new();
        clock.tick(0.0);
        clock.tick(100.0);
        assert!(clock.elapsed > 0.0);
        clock.paused = true;
        let at = clock.elapsed;
        clock.tick(200.0);
        assert_eq!(clock.elapsed, at, "ambient frozen");
        assert!(clock.real_delta > 0.0, "real time flows");
    }

    #[test]
    fn huge_gaps_clamp() {
        let mut clock = MachiClock::new();
        clock.tick(0.0);
        clock.tick(60000.0);
        assert!((clock.delta - MAX_STEP_SECONDS).abs() < 1e-9, "never a giant step");
    }

    #[test]
    fn resync_drops_the_stopped_stretch() {
        let mut clock = MachiClock::new();
        clock.tick(0.0);
        clock.resync();
        clock.tick(5000.0);
        assert_eq!(clock.delta, 0.0, "the first frame after resync counts nothing");
    }
}
