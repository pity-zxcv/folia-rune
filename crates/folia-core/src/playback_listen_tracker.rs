//! `playbackListenTracker`: credits only continuous rendered media time to listening reports.

pub const MAX_PROGRESS_STEP_SECONDS: f64 = 2.0;
pub const MIN_LISTEN_SECONDS: f64 = 30.0;
const RESTART_POSITION_SECONDS: f64 = 2.0;
const WALL_CLOCK_TOLERANCE: f64 = 1.25;
const WALL_CLOCK_GRACE_SECONDS: f64 = 2.0;

#[derive(Clone, Debug)]
struct PlaybackListenSession {
    song_key: String,
    media_id: String,
    total_seconds: f64,
    listened_seconds: f64,
    last_media_time: f64,
    started_at_ms: f64,
    settled: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackListenReport {
    pub media_id: String,
    pub song_key: String,
    pub played_seconds: u64,
    pub total_seconds: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaybackListenProgress {
    pub restarted: bool,
}

#[derive(Default)]
pub struct PlaybackListenTracker {
    session: Option<PlaybackListenSession>,
}

impl PlaybackListenTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self, song_key: &str, media_id: &str, total_seconds: f64, now_ms: f64) {
        self.session = Some(PlaybackListenSession {
            song_key: song_key.to_owned(),
            media_id: media_id.to_owned(),
            total_seconds: if total_seconds.is_finite() && total_seconds > 0.0 { total_seconds } else { 0.0 },
            listened_seconds: 0.0,
            last_media_time: f64::NAN,
            started_at_ms: now_ms,
            settled: false,
        });
    }

    pub fn clear(&mut self) {
        self.session = None;
    }

    pub fn song_key(&self) -> Option<&str> {
        self.session.as_ref().map(|session| session.song_key.as_str())
    }

    pub fn listened_seconds(&self) -> f64 {
        self.session.as_ref().map(|session| session.listened_seconds).unwrap_or(0.0)
    }

    pub fn handle_progress(&mut self, media_time_seconds: f64, now_ms: f64) -> PlaybackListenProgress {
        if !media_time_seconds.is_finite() || media_time_seconds < 0.0 {
            return PlaybackListenProgress::default();
        }
        let Some(session) = self.session.as_mut() else { return PlaybackListenProgress::default() };
        let previous = session.last_media_time;
        session.last_media_time = media_time_seconds;
        if !previous.is_finite() {
            return PlaybackListenProgress::default();
        }
        let delta = media_time_seconds - previous;
        if delta > 0.0 && delta <= MAX_PROGRESS_STEP_SECONDS {
            session.listened_seconds += delta;
            return PlaybackListenProgress::default();
        }
        let restarted = delta < 0.0
            && media_time_seconds <= RESTART_POSITION_SECONDS
            && qualifies(session, now_ms);
        PlaybackListenProgress { restarted }
    }

    pub fn settle(&mut self, now_ms: f64) -> Option<PlaybackListenReport> {
        let session = self.session.as_mut()?;
        if session.settled || !qualifies(session, now_ms) {
            return None;
        }
        session.settled = true;
        let capped = if session.total_seconds > 0.0 {
            session.listened_seconds.min(session.total_seconds)
        } else {
            session.listened_seconds
        };
        Some(PlaybackListenReport {
            media_id: session.media_id.clone(),
            song_key: session.song_key.clone(),
            played_seconds: capped.round() as u64,
            total_seconds: session.total_seconds.round() as u64,
        })
    }
}

fn qualifies(session: &PlaybackListenSession, now_ms: f64) -> bool {
    if session.listened_seconds < MIN_LISTEN_SECONDS {
        return false;
    }
    let elapsed_seconds = (now_ms - session.started_at_ms) / 1000.0;
    session.listened_seconds <= elapsed_seconds * WALL_CLOCK_TOLERANCE + WALL_CLOCK_GRACE_SECONDS
}
