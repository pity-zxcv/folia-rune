//! Song-recognition sheet host (folia-ui `recognize.rs` port): the global
//! Recognize hotkey opens a sheet that captures system output or microphone
//! audio through `folia-recognition`, fingerprints it locally, polls the
//! session events on the transport tick and records matches in the local
//! recognition history. Only generated fingerprints ever leave the machine.

use std::path::PathBuf;
use std::time::Duration;

use folia_recognition::{Event, History, Session, Song, Source};
use folia_store::Store;

use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionPhase {
    Listening,
    Identifying,
    Matched,
    NotFound,
    Silent,
    Failed,
}

impl RecognitionPhase {
    pub fn id(self) -> &'static str {
        match self {
            Self::Listening => "listening",
            Self::Identifying => "identifying",
            Self::Matched => "matched",
            Self::NotFound => "not_found",
            Self::Silent => "silent",
            Self::Failed => "failed",
        }
    }
}

pub struct RecognitionState {
    pub open: bool,
    pub source: Source,
    pub phase: RecognitionPhase,
    pub ms: u32,
    pub level: f32,
    pub song: Option<Song>,
    pub error: Option<String>,
    pub history: History,
    pub history_dirty: bool,
    pub opened_by_hotkeys: u32,
    session: Option<Session>,
    store_dir: Option<PathBuf>,
}

impl Default for RecognitionState {
    fn default() -> Self {
        Self {
            open: false,
            source: Source::System,
            phase: RecognitionPhase::Listening,
            ms: 0,
            level: 0.0,
            song: None,
            error: None,
            history: History::default(),
            history_dirty: false,
            opened_by_hotkeys: 0,
            session: None,
            store_dir: None,
        }
    }
}

impl RecognitionState {
    /// Called once in production with the profile's config directory; loads
    /// the local metadata-only history and enables persistence.
    pub fn attach_store(&mut self, config_dir: PathBuf) {
        self.history = Store::at(&config_dir).load_or_default::<History>();
        self.store_dir = Some(config_dir);
    }

    pub fn polling(&self) -> bool {
        self.open && self.session.is_some()
    }

    pub fn open(&mut self, from_hotkey: bool) {
        self.open = true;
        if from_hotkey {
            self.opened_by_hotkeys = self.opened_by_hotkeys.saturating_add(1);
        }
        self.restart();
    }

    fn restart(&mut self) {
        // Stop any previous capture worker before opening a new stream.
        if let Some(mut session) = self.session.take() {
            session.stop();
        }
        self.session = Some(Session::start(self.source));
        self.phase = RecognitionPhase::Listening;
        self.ms = 0;
        self.level = 0.0;
        self.song = None;
        self.error = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        if let Some(mut session) = self.session.take() {
            session.stop();
        }
    }

    pub fn retry(&mut self) {
        if self.open {
            self.restart();
        }
    }

    pub fn set_source(&mut self, source: Source) {
        if self.source != source {
            self.source = source;
            if self.open {
                self.restart();
            }
        }
    }

    pub fn poll(&mut self) {
        let events = self.session.as_ref().map_or_else(Vec::new, Session::poll);
        for event in events {
            match event {
                Event::Listening { ms, level } => {
                    self.ms = ms;
                    self.level = level;
                    self.phase = RecognitionPhase::Listening;
                }
                Event::Identifying { ms } => {
                    self.ms = ms;
                    self.phase = RecognitionPhase::Identifying;
                }
                Event::Matched { song, .. } => {
                    self.phase = RecognitionPhase::Matched;
                    self.song = Some(song.clone());
                    self.session = None;
                    self.record_history(song);
                }
                Event::NotFound => {
                    self.phase = RecognitionPhase::NotFound;
                    self.session = None;
                }
                Event::Silent => {
                    self.phase = RecognitionPhase::Silent;
                    self.session = None;
                }
                Event::Failed(error) => {
                    self.phase = RecognitionPhase::Failed;
                    self.error = Some(format!("{error:?}"));
                    self.session = None;
                }
            }
        }
        if self.history_dirty {
            self.history_dirty = false;
            if let Some(dir) = &self.store_dir {
                if let Err(error) = Store::at(dir).save(&self.history) {
                    tracing::warn!(%error, "recognition history save failed");
                }
            }
        }
    }

    fn record_history(&mut self, song: Song) {
        self.history.add(folia_recognition::history::entry(song, None, self.source));
        self.history_dirty = true;
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_dirty = true;
    }
}

impl AppState {
    pub fn attach_recognition_store(&mut self, config_dir: PathBuf) {
        self.recognition.attach_store(config_dir);
    }

    /// Global Recognize hotkey / command entry. The sheet opens immediately
    /// with the current source and starts listening.
    pub fn open_recognition(&mut self, from_hotkey: bool) {
        self.recognition.open(from_hotkey);
    }

    pub fn close_recognition(&mut self) {
        self.recognition.close();
    }

    pub fn retry_recognition(&mut self) {
        self.recognition.retry();
    }

    pub fn set_recognition_source(&mut self, source: Source) {
        self.recognition.set_source(source);
    }

    pub fn clear_recognition_history(&mut self) {
        self.recognition.clear_history();
    }

    pub fn poll_recognition(&mut self) {
        self.recognition.poll();
    }
}

/// Transport-tick pump: drain recognition events while a sheet is open and
/// arm the next poll so a listening capture keeps receiving frames even when
/// playback is idle.
pub fn tick(state: &mut AppState, tx: &mut rune::Tx) {
    if !state.recognition.open {
        return;
    }
    if state.recognition.polling() {
        tx.wake_after(Duration::from_millis(100));
    }
    state.poll_recognition();
}
