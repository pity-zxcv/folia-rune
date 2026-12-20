//! Dynamic AI OBS theme state machine (`useObsAiTheme`) with timers and generation injected.

use serde_json::Value;

pub const OBS_AI_THEME_DEBOUNCE_MS: f64 = 1000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ObsAiThemeRequest {
    pub generation: u64,
    pub lyrics_text: String,
    pub song_title: Option<String>,
}

struct PendingObsAiTheme {
    generation: u64,
    track_key: String,
    lyrics_text: String,
    song_title: Option<String>,
    deadline: f64,
}

pub struct ObsAiThemeController {
    theme: Option<Value>,
    prev_track_key: String,
    stale_lyrics: String,
    completed_for_key: String,
    failed_for_key: String,
    now_ms: f64,
    next_generation: u64,
    pending: Option<PendingObsAiTheme>,
    active_generation: u64,
}

impl Default for ObsAiThemeController {
    fn default() -> Self {
        Self {
            theme: None,
            prev_track_key: String::new(),
            stale_lyrics: String::new(),
            completed_for_key: String::new(),
            failed_for_key: String::new(),
            now_ms: 0.0,
            next_generation: 0,
            pending: None,
            active_generation: 0,
        }
    }
}

impl ObsAiThemeController {
    pub fn theme(&self) -> Option<&Value> {
        self.theme.as_ref()
    }

    /// Applies one upstream effect body. `track_key` is upstream's `"name artist"` key and
    /// `lyrics_text` the joined trimmed full text. Every dependency-changing render invalidates the
    /// previously scheduled generation exactly like the upstream effect cleanup.
    pub fn apply_effect(
        &mut self,
        enabled: bool,
        has_ai_config: bool,
        track_key: &str,
        song_title: Option<&str>,
        lyrics_text: &str,
    ) {
        self.active_generation = 0;
        if !enabled || !has_ai_config {
            self.theme = None;
            self.pending = None;
            return;
        }
        if track_key.is_empty() {
            return;
        }
        if track_key != self.prev_track_key {
            let first_song = self.prev_track_key.is_empty();
            self.prev_track_key = track_key.to_owned();
            self.stale_lyrics = if first_song { String::new() } else { lyrics_text.to_owned() };
            self.completed_for_key.clear();
            self.failed_for_key.clear();
            self.theme = None;
        }
        self.pending = None;
        if self.completed_for_key == track_key || self.failed_for_key == track_key {
            return;
        }
        if lyrics_text.is_empty() || lyrics_text == self.stale_lyrics {
            return;
        }
        self.next_generation += 1;
        self.pending = Some(PendingObsAiTheme {
            generation: self.next_generation,
            track_key: track_key.to_owned(),
            lyrics_text: lyrics_text.to_owned(),
            song_title: song_title.map(str::to_owned),
            deadline: self.now_ms + OBS_AI_THEME_DEBOUNCE_MS,
        });
    }

    /// Advances the injected clock and starts a generation when its debounce deadline arrives.
    pub fn advance(&mut self, elapsed_ms: f64) -> Option<ObsAiThemeRequest> {
        self.now_ms += elapsed_ms;
        let pending = self.pending.clone()?;
        if self.now_ms < pending.deadline {
            return None;
        }
        self.pending = None;
        self.active_generation = pending.generation;
        Some(ObsAiThemeRequest {
            generation: pending.generation,
            lyrics_text: pending.lyrics_text,
            song_title: pending.song_title,
        })
    }

    /// A generation promise resolved. Cancelled generations are ignored; a current one completes the song.
    pub fn resolve(&mut self, generation: u64, theme: Value) {
        if generation != self.active_generation {
            return;
        }
        self.completed_for_key = self.prev_track_key.clone();
        self.theme = Some(theme);
    }

    /// A genuine generation failure. Aborted/cancelled work should not be reported here.
    pub fn reject(&mut self, generation: u64) {
        if generation == self.active_generation {
            self.failed_for_key = self.prev_track_key.clone();
        }
    }
}

impl Clone for PendingObsAiTheme {
    fn clone(&self) -> Self {
        Self {
            generation: self.generation,
            track_key: self.track_key.clone(),
            lyrics_text: self.lyrics_text.clone(),
            song_title: self.song_title.clone(),
            deadline: self.deadline,
        }
    }
}
