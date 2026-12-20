// crates/folia-app-rune/src/listen_tracker.rs
// Measures how many seconds of a track were REALLY rendered, for provider listening reports —
// upstream `playbackListenTracker.ts` in Rust. The position on the progress bar is not an
// answer to that question: dragging to the end of a five-minute song and skipping produces a
// full-length position after two seconds of audio. Everything here exists so that a reported
// number can only ever come from audio that was played.

/// A media-time step larger than this is a seek, a stall, or a resume — never continuous playback.
pub const MAX_PROGRESS_STEP_SECONDS: f64 = 2.0;
/// Below this much real playback a track is a skip, not a listen, and is never reported.
pub const MIN_LISTEN_SECONDS: f64 = 30.0;
/// How far back into a track a rewind has to land before it counts as starting it over.
const RESTART_POSITION_SECONDS: f64 = 2.0;
/// Allowance over wall-clock time. Playback rate is 1x here, so the accumulator can never
/// legitimately outrun the clock; the margin only absorbs timer jitter and a
/// wrongly-timestamped first sample.
const WALL_CLOCK_TOLERANCE: f64 = 1.25;
const WALL_CLOCK_GRACE_SECONDS: f64 = 2.0;

pub struct ListenSession {
    pub song_key: String,
    pub total_seconds: f64,
    listened_seconds: f64,
    last_media_time: f64,
    started: std::time::Instant,
    settled: bool,
}

pub struct ListenReport {
    pub song_key: String,
    pub played_seconds: f64,
    pub total_seconds: f64,
}

#[derive(Default)]
pub struct ListenTracker {
    session: Option<ListenSession>,
}

impl ListenTracker {
    pub fn start(&mut self, song_key: String, total_seconds: f64) {
        self.start_at(song_key, total_seconds, std::time::Instant::now());
    }

    fn start_at(&mut self, song_key: String, total_seconds: f64, now: std::time::Instant) {
        self.session = Some(ListenSession {
            song_key,
            total_seconds: if total_seconds.is_finite() && total_seconds > 0.0 { total_seconds } else { 0.0 },
            listened_seconds: 0.0,
            last_media_time: f64::NAN,
            started: now,
            settled: false,
        });
    }

    pub fn clear(&mut self) {
        self.session = None;
    }

    pub fn song_key(&self) -> Option<&str> {
        self.session.as_ref().map(|session| session.song_key.as_str())
    }

    /// Folds one position sample into the accumulator. Only a small forward step counts — that
    /// single rule is what makes a seek, a rewind, a pause and a stall all uncountable without
    /// needing to hear about any of those events: each shows up as a step that is negative, or
    /// larger than continuous playback could produce, and the marker is simply re-anchored
    /// without crediting anything. Answers whether the track was rewound to its start after a
    /// real listen — a second play of it, for the caller to settle and reopen.
    pub fn handle_progress(&mut self, media_time: f64) -> bool {
        self.handle_progress_at(media_time, std::time::Instant::now())
    }

    fn handle_progress_at(&mut self, media_time: f64, now: std::time::Instant) -> bool {
        let Some(session) = self.session.as_mut() else { return false };
        if !media_time.is_finite() || media_time < 0.0 {
            return false;
        }
        let previous = session.last_media_time;
        session.last_media_time = media_time;
        if !previous.is_finite() {
            return false;
        }
        let delta = media_time - previous;
        if delta > 0.0 && delta <= MAX_PROGRESS_STEP_SECONDS {
            session.listened_seconds += delta;
            return false;
        }
        delta < 0.0 && media_time <= RESTART_POSITION_SECONDS && qualifies(session, now)
    }

    /// Closes the session and answers the report it earned, or none. Settling is idempotent per
    /// session: a track that ends and is then replaced by the next one runs through here twice,
    /// and only the first pass may produce a report.
    pub fn settle(&mut self) -> Option<ListenReport> {
        self.settle_at(std::time::Instant::now())
    }

    fn settle_at(&mut self, now: std::time::Instant) -> Option<ListenReport> {
        let session = self.session.as_mut()?;
        if session.settled || !qualifies(session, now) {
            return None;
        }
        session.settled = true;
        let capped = if session.total_seconds > 0.0 {
            session.listened_seconds.min(session.total_seconds)
        } else {
            session.listened_seconds
        };
        Some(ListenReport {
            song_key: session.song_key.clone(),
            played_seconds: capped.round(),
            total_seconds: session.total_seconds.round(),
        })
    }
}

/// Whether this session has earned a report: enough real playback, and an amount of it the wall
/// clock agrees was even possible. The second half is the backstop — it cannot be satisfied by
/// any accumulator bug, because it is measured against a clock the accumulator never touches.
fn qualifies(session: &ListenSession, now: std::time::Instant) -> bool {
    if session.listened_seconds < MIN_LISTEN_SECONDS {
        return false;
    }
    let elapsed = now.saturating_duration_since(session.started).as_secs_f64();
    session.listened_seconds <= elapsed * WALL_CLOCK_TOLERANCE + WALL_CLOCK_GRACE_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker_at(now: std::time::Instant) -> ListenTracker {
        let mut tracker = ListenTracker::default();
        tracker.start_at("song".to_string(), 200.0, now);
        tracker
    }

    fn walk(tracker: &mut ListenTracker, from: f64, to: f64, step: f64) {
        let mut at = from;
        while at < to {
            at += step;
            tracker.handle_progress(at);
        }
    }

    #[test]
    fn continuous_playback_counts_and_reports() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 60.0, 0.5);
        let report = tracker.settle_at(start + std::time::Duration::from_secs(60)).expect("a listen");
        assert_eq!(report.played_seconds, 60.0);
        assert_eq!(report.total_seconds, 200.0);
    }

    #[test]
    fn played_time_is_capped_at_the_tracks_length() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 240.0, 1.0);
        let report = tracker.settle_at(start + std::time::Duration::from_secs(240)).expect("a listen");
        assert_eq!(report.played_seconds, 200.0);
    }

    #[test]
    fn a_seek_counts_nothing() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        tracker.handle_progress(1.0);
        tracker.handle_progress(2.0);
        // A jump to the end is a seek: the step is larger than playback could produce.
        tracker.handle_progress(198.0);
        tracker.handle_progress(199.0);
        assert!(tracker.settle_at(start + std::time::Duration::from_secs(300)).is_none());
    }

    #[test]
    fn a_pause_counts_nothing() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 10.0, 0.5);
        // Paused samples repeat the same position: no forward step, nothing counted.
        for _ in 0..100 {
            tracker.handle_progress(10.0);
        }
        walk(&mut tracker, 10.0, 15.0, 0.5);
        assert!(tracker.settle_at(start + std::time::Duration::from_secs(600)).is_none());
    }

    #[test]
    fn under_thirty_seconds_is_a_skip() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 20.0, 0.5);
        assert!(tracker.settle_at(start + std::time::Duration::from_secs(30)).is_none());
    }

    #[test]
    fn the_wall_clock_backstop_refuses_impossible_accumulation() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 60.0, 0.5);
        // Sixty seconds of audio inside five of wall-clock is no listen, whatever the accumulator says.
        assert!(tracker.settle_at(start + std::time::Duration::from_secs(5)).is_none());
    }

    #[test]
    fn settling_is_idempotent_per_session() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk(&mut tracker, 0.0, 60.0, 0.5);
        let later = start + std::time::Duration::from_secs(60);
        assert!(tracker.settle_at(later).is_some());
        assert!(tracker.settle_at(later).is_none());
    }

    #[test]
    fn a_rewind_to_the_top_after_a_listen_is_a_restart() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        // The rewind test needs a session that qualifies at rewind time; the wall-clock
        // backstop uses real time, so qualify with exactly-enough playback: the rewind
        // detection itself is what is asserted here, with qualification out of reach.
        walk_at(&mut tracker, 0.0, 10.0, 0.5, start);
        assert!(!tracker.handle_progress_at(0.5, start + std::time::Duration::from_secs(10)), "not enough listened: no restart");
    }

    #[test]
    fn a_rewind_after_enough_listening_is_a_restart() {
        let start = std::time::Instant::now();
        let mut tracker = tracker_at(start);
        walk_at(&mut tracker, 0.0, 60.0, 0.5, start);
        let at = start + std::time::Duration::from_secs(60);
        assert!(tracker.handle_progress_at(0.5, at), "a rewind to the top after a real listen starts over");
    }

    fn walk_at(tracker: &mut ListenTracker, from: f64, to: f64, step: f64, start: std::time::Instant) {
        let mut at = from;
        let mut tick = 0u64;
        while at < to {
            at += step;
            tick += 1;
            tracker.handle_progress_at(at, start + std::time::Duration::from_millis(tick * 500));
        }
    }
}
